//! PDF pages through Windows' own PDF engine (Windows.Data.Pdf, part of Windows 10 and 11):
//! no extra library. A page renders to PNG at the width asked for and is decoded to BGRA.
//!
//! WinRT calls block (`.get()`): use a worker thread, never the UI thread.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use anyhow::{Context, anyhow};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{DataReader, IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Storage::{FileAccessMode, StorageFile};
use windows::Win32::System::WinRT::CreateRandomAccessStreamOnFile;
use windows::core::{HSTRING, PCWSTR};

use crate::thumbs::Bgra;

/// Widest page we render for the screen (physical pixels); wider requests are capped.
pub const MAX_WIDTH: u32 = 4096;

/// Widest page drawn to be saved as a picture (issue 3407: at 600 dpi an A4 page is 4961 px wide, and the screen's 4096 cut it
/// short without a word). The converter keeps the picture's total pixels within a budget of its own, see `convert_documents`.
pub const MAX_EXPORT_WIDTH: u32 = 16_384;

/// How many times wider than asked Windows' PDF engine draws a page on this display, as the bits of an `f32` (0: not measured yet).
/// On a display scaled to 150 % it multiplies the width asked for by 1.4 whatever the DPI awareness of the thread or the process
/// (measured unaware, per-monitor aware v2 for the thread and for the process): a page asked 400 px wide came out 560, so the
/// viewer's pictures and the converter's page pictures were that much too big. Measured by [`Pdf::render_up_to`], which asks for
/// the width divided by it.
static ENGINE_SCALE: AtomicU32 = AtomicU32::new(0);

/// The width the page is drawn at to measure [`ENGINE_SCALE`]: wide enough that rounding to a whole pixel changes the factor by
/// well under a pixel at the widths asked for, narrow enough to cost next to nothing.
const SCALE_PROBE_WIDTH: u32 = 480;

/// How many pixels a drawn page may differ from the size asked for before it is resampled: a pixel or two of rounding is cut off
/// or padded in white instead, which keeps the text sharp.
const ROUNDING_SLACK: u32 = 2;

/// An open PDF.
pub struct Pdf {
    doc: PdfDocument,
}

/// Why a PDF can't be shown.
#[derive(Debug, PartialEq, Eq)]
pub enum PdfError {
    /// Protected with a password.
    Password,
    /// Not readable as a PDF (damaged, or not a PDF).
    Unreadable,
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PdfError::Password => "the PDF is protected with a password",
            PdfError::Unreadable => "the file can't be read as a PDF",
        })
    }
}

impl std::error::Error for PdfError {}

/// WinRT needs the calling thread in an apartment; a worker thread may have none yet.
fn ensure_apartment() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // S_FALSE / RPC_E_CHANGED_MODE (already initialized, maybe as STA) are fine for WinRT
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Whether this process has opened a PDF: Windows' PDF engine is loaded then, with a device of its own on the graphics card.
static USED: AtomicBool = AtomicBool::new(false);

/// Ends this process at once with `code` when it has opened a PDF; does nothing in any other. To be called last, when everything is
/// saved and closed.
///
/// WHY: such a process did not end. Windows' PDF engine lets go of its device on the graphics card only while the process is being
/// taken down (when its DLL is unloaded), and every other thread is gone by then, those of the graphics driver too. On an Intel Iris
/// Xe the driver then waits for them for good, turning in a loop: the program was closed, but its process stayed, kept one processor
/// core busy, and `taskkill` could not end it. Ending the process this way skips that unloading; Windows takes back the
/// memory, the files and the device itself.
pub fn end_process_after_use(code: i32) {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    if USED.load(Ordering::Acquire) {
        let _ = unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
    }
}

/// Asks Windows' engine for the document at `path`. The outer error: the file was not handed over; the inner: the engine's.
fn load(path: &Path, password: Option<&str>) -> anyhow::Result<windows::core::Result<PdfDocument>> {
    // (every failure is logged with its code: "can't be read as a PDF" was all a reporter saw for every PDF, issue 4565)
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
        .and_then(|op| op.join())
        .inspect_err(|e| log::warn!("pdf: Windows did not give the file {}: {e:?}", path.display()))
        .with_context(|| path.display().to_string())?;
    Ok(match password {
        Some(p) => PdfDocument::LoadFromFileWithPasswordAsync(&file, &HSTRING::from(p)).and_then(|op| op.join()),
        None => PdfDocument::LoadFromFileAsync(&file).and_then(|op| op.join()),
    })
}

/// [`load`] past 260 characters: `StorageFile` refuses such a path, with `\\?\` or without, so the engine gets a stream of the file.
fn load_long(path: &Path, password: Option<&str>) -> anyhow::Result<windows::core::Result<PdfDocument>> {
    let w = crate::wide::long_path(path);
    // SAFETY: `w` ends in a zero
    let file: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(PCWSTR(w.as_ptr()), FileAccessMode::Read.0 as u32) }
        .inspect_err(|e| log::warn!("pdf: Windows did not give the file {}: {e:?}", path.display()))
        .with_context(|| path.display().to_string())?;
    Ok(match password {
        Some(p) => PdfDocument::LoadFromStreamWithPasswordAsync(&file, &HSTRING::from(p)).and_then(|op| op.join()),
        None => PdfDocument::LoadFromStreamAsync(&file).and_then(|op| op.join()),
    })
}

impl Pdf {
    pub fn open(path: &Path, password: Option<&str>) -> anyhow::Result<Pdf> {
        ensure_apartment();
        USED.store(true, Ordering::Release);
        let opened = if path.as_os_str().encode_wide().count() < 260 {
            load(path, password)?
        } else {
            load_long(path, password)?
        };
        match opened {
            Ok(doc) => Ok(Pdf { doc }),
            // 0x8007052B ERROR_WRONG_PASSWORD
            Err(e) if e.code().0 as u32 == 0x8007_052B => Err(PdfError::Password.into()),
            Err(e) => {
                log::warn!("pdf: Windows' PDF engine did not open {}: {e:?}", path.display());
                Err(PdfError::Unreadable.into())
            }
        }
    }

    pub fn page_count(&self) -> u32 {
        self.doc.PageCount().unwrap_or(0)
    }

    /// Page size in DIPs (1/96 inch), as the page is shown (rotation applied).
    pub fn page_size(&self, index: u32) -> anyhow::Result<(f32, f32)> {
        let s = self.doc.GetPage(index)?.Size()?;
        Ok((s.Width, s.Height))
    }

    /// Renders page `index` (0-based) `width` pixels wide, on white.
    pub fn render(&self, index: u32, width: u32) -> anyhow::Result<Bgra> {
        self.render_up_to(index, width, MAX_WIDTH)
    }

    /// [`render`](Self::render) with another widest width: pictures made from the pages ([`MAX_EXPORT_WIDTH`]). The picture is
    /// exactly the width asked for (and the height the page's shape gives it), on a scaled display too: see [`ENGINE_SCALE`].
    pub fn render_up_to(&self, index: u32, width: u32, widest: u32) -> anyhow::Result<Bgra> {
        let want = width.clamp(16, widest);
        let page = self.doc.GetPage(index)?;
        let size = page.Size()?;
        let want_h = ((want as f32 * size.Height / size.Width.max(1.0)).round() as u32).max(1);
        if engine_scale().is_none() {
            let probe = draw(&page, SCALE_PROBE_WIDTH)?;
            learn_scale(SCALE_PROBE_WIDTH, probe.width);
        }
        let mut ask = width_to_ask(want, engine_scale().unwrap_or(1.0));
        let mut img = draw(&page, ask)?;
        learn_scale(ask, img.width);
        if img.width.abs_diff(want) > ROUNDING_SLACK {
            // the factor moved since it was measured (the display's scale changed): once more with the new one
            ask = width_to_ask(want, engine_scale().unwrap_or(1.0));
            img = draw(&page, ask)?;
            learn_scale(ask, img.width);
        }
        if img.width == want && img.height == want_h {
            return Ok(img);
        }
        if img.width.abs_diff(want) <= ROUNDING_SLACK && img.height.abs_diff(want_h) <= ROUNDING_SLACK {
            return Ok(fit_to(img, want, want_h));
        }
        resample(img, want, want_h)
    }
}

/// The measured [`ENGINE_SCALE`], if there is one.
fn engine_scale() -> Option<f32> {
    let v = f32::from_bits(ENGINE_SCALE.load(Ordering::Relaxed));
    (v.is_finite() && v > 0.0).then_some(v)
}

/// The factor a page asked `asked` px wide and drawn `got` px wide shows, when it can be believed: a width that is small is rounded
/// too coarsely, and a factor far from 1 is not the display's scale.
fn scale_from(asked: u32, got: u32) -> Option<f32> {
    if asked < 200 {
        return None;
    }
    let s = got as f32 / asked as f32;
    (0.5..=4.0).contains(&s).then_some(s)
}

fn learn_scale(asked: u32, got: u32) {
    if let Some(s) = scale_from(asked, got) {
        ENGINE_SCALE.store(s.to_bits(), Ordering::Relaxed);
    }
}

/// The width to ask the engine for so that it draws a page `want` px wide, given the factor it multiplies the width by. Pure.
fn width_to_ask(want: u32, scale: f32) -> u32 {
    if !(scale.is_finite() && scale > 0.0) {
        return want;
    }
    ((want as f32 / scale).round() as u32).max(1)
}

/// The picture cut off at the right and the bottom, or padded with white there, to exactly `w` x `h`. Pure.
fn fit_to(img: Bgra, w: u32, h: u32) -> Bgra {
    let mut data = vec![255u8; w as usize * h as usize * 4];
    let (copy_w, copy_h) = (img.width.min(w) as usize, img.height.min(h) as usize);
    for y in 0..copy_h {
        let from = y * img.width as usize * 4;
        let to = y * w as usize * 4;
        data[to..to + copy_w * 4].copy_from_slice(&img.data[from..from + copy_w * 4]);
    }
    Bgra { width: w, height: h, data }
}

/// The picture scaled to `w` x `h`: only for a page that is still far off the size asked for, which is when the width to ask
/// is capped by the engine and not a matter of rounding.
fn resample(img: Bgra, w: u32, h: u32) -> anyhow::Result<Bgra> {
    let (iw, ih) = (img.width, img.height);
    let rgba = image::RgbaImage::from_raw(iw, ih, img.data).ok_or_else(|| anyhow!("page image of {iw} x {ih} has the wrong size"))?;
    let scaled = image::imageops::resize(&rgba, w, h, image::imageops::FilterType::Lanczos3);
    Ok(Bgra { width: w, height: h, data: scaled.into_raw() })
}

/// Page `page` drawn by the engine with the width `ask` asked for, as BGRA. What comes out may be wider, see [`ENGINE_SCALE`].
fn draw(page: &windows::Data::Pdf::PdfPage, ask: u32) -> anyhow::Result<Bgra> {
    let stream = InMemoryRandomAccessStream::new()?;
    let opts = PdfPageRenderOptions::new()?;
    opts.SetDestinationWidth(ask)?;
    page.RenderWithOptionsToStreamAsync(&stream, &opts)?.join()?;
    let size = u32::try_from(stream.Size()?).map_err(|_| anyhow!("page image too large"))?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut png = vec![0u8; size as usize];
    reader.ReadBytes(&mut png)?;
    let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png)?.into_rgba8();
    let (w, h) = img.dimensions();
    let mut data = img.into_raw();
    for px in data.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Ok(Bgra { width: w, height: h, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The preview pane shows whatever file is selected: that file must still be renamed and deleted while it is shown.
    #[test]
    fn an_open_pdf_does_not_hold_its_file() {
        let dir = std::env::temp_dir().join(format!("rf-pdf-hold-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.pdf"), dir.join("b.pdf"));
        tiny_pdf(&a);
        let pdf = Pdf::open(&a, None).unwrap();
        std::fs::rename(&a, &b).expect("rename while it is open");
        std::fs::remove_file(&b).expect("delete while it is open");
        assert!(pdf.render(0, 100).is_ok(), "and it can still be drawn");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Opens and draws the first page of each file named in RF_PDFS (parted by `|`), with the time each step takes.
    #[test]
    #[ignore]
    fn time_first_page() {
        for f in std::env::var("RF_PDFS").unwrap().split('|') {
            let t = std::time::Instant::now();
            let pdf = Pdf::open(Path::new(f), None).unwrap();
            let opened = t.elapsed();
            pdf.render(0, 1024).unwrap();
            println!("{} KB, {} pages, opened in {opened:?}, first page after {:?}", std::fs::metadata(f).unwrap().len() / 1024, pdf.page_count(), t.elapsed());
        }
    }

    /// A one-page PDF, 200 x 100 pt, with a filled rectangle.
    fn tiny_pdf(path: &Path) {
        let content = b"0 0 1 rg 20 20 160 60 re f";
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>".to_string(),
            format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), std::str::from_utf8(content).unwrap()),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for o in offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn renders_a_page() {
        let p = std::env::temp_dir().join(format!("rf-pdf-{}.pdf", std::process::id()));
        tiny_pdf(&p);
        let pdf = Pdf::open(&p, None).unwrap();
        assert_eq!(pdf.page_count(), 1);
        let (w, h) = pdf.page_size(0).unwrap();
        // 200 x 100 pt = 266.7 x 133.3 DIP
        assert!((w - 266.7).abs() < 1.0 && (h - 133.3).abs() < 1.0, "{w} x {h}");
        let img = pdf.render(0, 400).unwrap();
        assert_eq!((img.width, img.height), (400, 200));
        // the middle is the blue rectangle (BGRA), a corner is white
        let at = |x: u32, y: u32| &img.data[((y * img.width + x) * 4) as usize..][..3];
        assert_eq!(at(200, 100), &[255, 0, 0]);
        assert_eq!(at(2, 2), &[255, 255, 255]);
        let _ = std::fs::remove_file(&p);
        let bad = std::env::temp_dir().join(format!("rf-pdf-bad-{}.pdf", std::process::id()));
        std::fs::write(&bad, b"%PDF-1.4 bozuk").unwrap();
        let e = Pdf::open(&bad, None).err().unwrap();
        assert_eq!(e.downcast_ref::<PdfError>(), Some(&PdfError::Unreadable));
        let _ = std::fs::remove_file(&bad);
    }

    /// On a display scaled to 150 % the engine draws 1.4 times the width asked for: ask for less, so that the page comes out as wide
    /// as it was wanted. At 100 % (or when no factor is known) the width is asked as it is.
    #[test]
    fn the_width_asked_for_undoes_the_engines_factor() {
        assert_eq!(width_to_ask(400, 1.4), 286);
        assert_eq!(width_to_ask(827, 1.4), 591);
        assert_eq!(width_to_ask(400, 1.0), 400);
        assert_eq!(width_to_ask(400, 0.0), 400);
        assert_eq!(width_to_ask(400, f32::NAN), 400);
        assert_eq!(width_to_ask(1, 1.4), 1);
    }

    /// A pixel or two of rounding is cut off or padded in white at the right and the bottom, never resampled (that blurs text).
    #[test]
    fn a_page_a_pixel_off_is_cut_or_padded_in_white_not_resampled() {
        // 3 x 2, each pixel told apart by its first byte
        let img = Bgra { width: 3, height: 2, data: (0..6u8).flat_map(|i| [i, 9, 9, 9]).collect() };
        let cut = fit_to(Bgra { width: 3, height: 2, data: img.data.clone() }, 2, 1);
        assert_eq!((cut.width, cut.height), (2, 1));
        assert_eq!(cut.data, vec![0, 9, 9, 9, 1, 9, 9, 9]);
        let padded = fit_to(Bgra { width: 3, height: 2, data: img.data.clone() }, 4, 3);
        assert_eq!((padded.width, padded.height), (4, 3));
        assert_eq!(padded.data.len(), 4 * 3 * 4);
        assert_eq!(&padded.data[..16], &[0, 9, 9, 9, 1, 9, 9, 9, 2, 9, 9, 9, 255, 255, 255, 255]);
        assert_eq!(&padded.data[16..20], &[3, 9, 9, 9], "the second row starts where the picture's does");
        assert!(padded.data[32..].iter().all(|&b| b == 255), "the added row is white");
        let same = fit_to(Bgra { width: 3, height: 2, data: img.data.clone() }, 3, 2);
        assert_eq!(same.data, img.data);
    }

    /// The factor is believed from a page drawn wide enough, and only when it is near what a display's scale gives.
    #[test]
    fn the_engines_factor_is_measured_from_a_wide_enough_page() {
        assert_eq!(scale_from(480, 672), Some(1.4));
        assert_eq!(scale_from(480, 480), Some(1.0));
        assert_eq!(scale_from(100, 140), None, "too narrow: rounding changes the factor");
        assert_eq!(scale_from(480, 5), None);
        assert_eq!(scale_from(480, 5000), None);
    }

    /// The process of the test below: it has a device on the graphics card, as a program with windows has, draws a page unless told
    /// not to, and ends the way rustyfiles does.
    #[test]
    fn ending_child() {
        use windows::Win32::Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*};
        let Ok(how) = std::env::var("RUSTYFILES_PDF_END_TEST") else { return };
        let mut device = None;
        let _ = unsafe {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None)
        };
        if how != "no-pdf" {
            let p = std::env::temp_dir().join(format!("rf-pdf-end-{}.pdf", std::process::id()));
            tiny_pdf(&p);
            Pdf::open(&p, None).unwrap().render(0, 400).unwrap();
            let _ = std::fs::remove_file(&p);
        }
        end_process_after_use(7);
        std::process::exit(3);
    }

    /// How a child that ends as `how` ended: its exit code, `None` when it was still there after ten seconds.
    fn ended(how: &str) -> Option<i32> {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "look::pdf::tests::ending_child", "--nocapture"])
            .env("RUSTYFILES_PDF_END_TEST", how)
            .spawn()
            .unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < until {
            if let Some(s) = child.try_wait().unwrap() {
                return s.code();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = child.kill();
        None
    }

    #[test]
    fn a_process_that_drew_a_page_ends() {
        assert_eq!(ended("no-pdf"), Some(3), "one that drew no page goes on to its usual end");
        assert_eq!(ended("pdf"), Some(7), "the process ends at once, with its own exit code");
    }

    /// `StorageFile` refuses such a path, with `\\?\` or without: DirectLook said the file could not be read as a PDF.
    #[test]
    fn a_pdf_past_260_characters_is_drawn() {
        let base = std::env::temp_dir().join(format!("rf-pdf-long-{}", std::process::id()));
        let deep = base.join("a".repeat(120)).join("b".repeat(120));
        std::fs::create_dir_all(&deep).unwrap();
        let (p, moved) = (deep.join("a.pdf"), deep.join("b.pdf"));
        tiny_pdf(&p);
        let said = |e: anyhow::Error| format!("{e:#}");
        let drawn = Pdf::open(&p, None).map_err(said).and_then(|pdf| {
            // and the file is not held, as with a shorter path
            std::fs::rename(&p, &moved).map_err(|e| e.to_string())?;
            pdf.render(0, 100).map(|i| (i.width, i.height)).map_err(said)
        });
        let with_password = Pdf::open(&moved, Some("secret")).map(|pdf| pdf.page_count()).map_err(said);
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!((drawn, with_password), (Ok((100, 50)), Ok(1)));
    }
}
