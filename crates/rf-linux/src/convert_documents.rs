//! Pictures into a PDF on Linux: the Windows build's `convert_documents` (crates/rf-win/src/convert_documents.rs) with the
//! pictures read by the `image` crate, upright as their EXIF asks, instead of Windows' decoders. The PDF itself is written by
//! `rf_convert::PicturePdf`, as there, and nothing is ever replaced (`rf_convert::write_new`). The pages of a PDF into pictures
//! are drawn by poppler's `pdftoppm` (the PDF renderer most Linux desktops have, in the package `poppler-utils`), one page at a
//! time, and written in the format asked for like on Windows.
//!
//! Runs on a worker thread: decoding blocks.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use rf_convert::{Picture, PictureFormat, PictureOptions};

use crate::convert::Outcome;

/// Pictures a PDF keeps pixel for pixel: the formats that are lossless themselves. A photograph is stored as a JPEG of the
/// quality asked for, as on Windows, so a hundred photographs do not make a gigabyte.
fn kept_lossless(ext: &str) -> bool {
    !(matches!(ext, "jpg" | "jpeg" | "jpe" | "jfif" | "webp" | "heic" | "heif" | "avif" | "jxl") || rf_convert::is_camera_raw(ext))
}

/// One picture decoded, upright, as 8-bit RGBA.
fn decode_rgba(source: &Path) -> anyhow::Result<(u32, u32, Vec<u8>)> {
    let img = crate::thumbnails::open_oriented(source)?;
    let (w, h) = img.dimensions();
    Ok((w, h, img.into_raw()))
}

/// What became of a set of pictures written into one PDF.
pub struct PdfMade {
    pub path: PathBuf,
    /// Pictures that could not be read and are not in the PDF, with why.
    pub skipped: Vec<(PathBuf, String)>,
    /// Pictures in the PDF.
    pub pages: usize,
}

/// What became of one PDF turned into pictures.
pub struct PagesOutcome {
    pub source: PathBuf,
    pub result: anyhow::Result<Vec<PathBuf>>,
}

/// `sources` (in the name order of the selection) written as the pages of ONE PDF in the first picture's folder, named after
/// that folder (or the one picture). A picture that cannot be read is skipped and said in `skipped`; the PDF is made of the
/// others. `None` when cancelled before anything was written.
pub fn pictures_to_pdf(
    sources: &[PathBuf],
    options: &PictureOptions,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u32, u32, &str) + Sync),
) -> anyhow::Result<Option<PdfMade>> {
    let mut ordered: Vec<&PathBuf> = sources.iter().collect();
    ordered.sort_by(|a, b| rf_convert::natural_cmp(&a.file_name().unwrap_or_default().to_string_lossy(), &b.file_name().unwrap_or_default().to_string_lossy()));
    let first = ordered.first().ok_or_else(|| anyhow::anyhow!("no pictures given"))?;
    let dir = first.parent().ok_or_else(|| anyhow::anyhow!("{} has no folder", first.display()))?;
    let total = ordered.len() as u32;
    let mut pdf = rf_convert::PicturePdf::new();
    let mut skipped = Vec::new();
    for (i, source) in ordered.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let lossless = kept_lossless(&rf_convert::ext_of(source));
        // (a decoder that panics ends this picture, not the conversion)
        let added = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (w, h, rgba) = decode_rgba(source)?;
            // a see-through photograph is flattened by the JPEG path itself; a huge lossless one would make a huge file
            let lossless = lossless && (w as u64 * h as u64) <= 24_000_000;
            pdf.add(&rgba, w, h, lossless, options.quality)
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("the file could not be read as a picture")));
        if let Err(e) = added {
            skipped.push(((*source).clone(), format!("{e:#}")));
        }
        progress(i as u32 + 1, total, &name);
    }
    anyhow::ensure!(!pdf.is_empty(), "none of the pictures could be read{}", skipped.first().map(|(_, why)| format!(" ({why})")).unwrap_or_default());
    let pages = pdf.len();
    // the name: the one picture's, else the folder's
    let stem = if sources.len() == 1 {
        first.file_stem().map(|s| s.to_string_lossy().into_owned())
    } else {
        dir.file_name().map(|s| s.to_string_lossy().into_owned())
    }
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| first.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "pictures".into()));
    let bytes = pdf.finish(&stem);
    let path = rf_convert::write_new(dir, &format!("{stem}.pdf"), &bytes)?;
    Ok(Some(PdfMade { path, skipped, pages }))
}

/// Each picture of `sources` as a PDF of its own next to it.
pub fn pictures_to_pdfs(sources: &[PathBuf], options: &PictureOptions, cancel: &AtomicBool, progress: &(dyn Fn(u32, u32, &str) + Sync)) -> Vec<Outcome> {
    let total = sources.len() as u32;
    let mut out = Vec::new();
    for (i, source) in sources.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let result = pictures_to_pdf(std::slice::from_ref(source), options, cancel, &|_, _, _| {})
            .and_then(|made| made.map(|m| m.path).ok_or_else(|| anyhow::anyhow!("cancelled")));
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.push(Outcome { source: source.clone(), result });
        progress(i as u32 + 1, total, &name);
    }
    out
}

/// The most pixels wide a page is drawn for a picture, whatever the dots an inch asked for (as on Windows).
const MAX_PAGE_WIDTH: u32 = 16_384;

/// The most pixels in all one page picture has (100 million: 400 MB as RGBA while it is made). A bigger page or dpi is drawn smaller.
const MAX_PAGE_PIXELS: u64 = 100_000_000;

/// The dots an inch a page of `w_pt` x `h_pt` points (72 to the inch) is drawn at when `dpi` is asked: `dpi` itself, brought down
/// until the picture is no wider than [`MAX_PAGE_WIDTH`] and has no more than [`MAX_PAGE_PIXELS`] pixels, so that a request for more
/// than the machine can hold gives the biggest picture it can instead of none. Pure.
fn dpi_for(w_pt: f64, h_pt: f64, dpi: u32) -> u32 {
    let (w_pt, h_pt) = (w_pt.max(1.0), h_pt.max(1.0));
    let mut dpi = f64::from(dpi.max(1));
    let width = w_pt * dpi / 72.0;
    if width > f64::from(MAX_PAGE_WIDTH) {
        dpi *= f64::from(MAX_PAGE_WIDTH) / width;
    }
    let pixels = (w_pt * dpi / 72.0) * (h_pt * dpi / 72.0);
    if pixels > MAX_PAGE_PIXELS as f64 {
        dpi *= (MAX_PAGE_PIXELS as f64 / pixels).sqrt();
    }
    dpi.floor().max(1.0) as u32
}

/// What `pdfinfo` says of a PDF: how many pages it has and the size of each in points (1/72 inch), width then height, as the page is
/// drawn: `pdfinfo` gives the size of a page that is turned a quarter or three quarters (`Page    1 rot:   90`) as it was before the
/// turn, so its width and height change places here.
pub(crate) struct PdfInfo {
    pub(crate) pages: u32,
    pub(crate) sizes: Vec<(f64, f64)>,
}

/// `Page    2 rot:  90` as (2, 90). Any other line is `None`.
fn page_rot_line(line: &str) -> Option<(usize, u32)> {
    let (number, rest) = line.strip_prefix("Page ")?.trim_start().split_once(' ')?;
    let degrees = rest.trim_start().strip_prefix("rot:")?.trim();
    Some((number.parse().ok()?, degrees.parse().ok()?))
}

/// `Page    2 size: 595.276 x 841.89 pts (A4)` as (2, 595.276, 841.89). Any other line is `None`.
fn page_size_line(line: &str) -> Option<(usize, f64, f64)> {
    let (number, rest) = line.strip_prefix("Page ")?.trim_start().split_once(' ')?;
    let mut words = rest.trim_start().strip_prefix("size:")?.split_whitespace();
    let (w, _times, h) = (words.next()?, words.next()?, words.next()?);
    Some((number.parse().ok()?, w.parse().ok()?, h.parse().ok()?))
}

/// The pages and the page sizes in the text `pdfinfo -f 1 -l N` prints. Pure.
fn parse_pdfinfo(text: &str) -> PdfInfo {
    let mut pages = 0;
    let mut numbered: Vec<(usize, f64, f64)> = Vec::new();
    let mut turned = std::collections::HashSet::new();
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("Pages:") {
            pages = n.trim().parse().unwrap_or(0);
        } else if let Some(size) = page_size_line(line) {
            numbered.push(size);
        } else if let Some((n, degrees)) = page_rot_line(line) {
            if degrees % 180 == 90 {
                turned.insert(n);
            }
        }
    }
    for (n, w, h) in &mut numbered {
        if turned.contains(n) {
            std::mem::swap(w, h);
        }
    }
    numbered.sort_by_key(|(n, _, _)| *n);
    PdfInfo { pages, sizes: numbered.into_iter().map(|(_, w, h)| (w, h)).collect() }
}

/// The first line poppler said on its error output, without its "Command Line Error: " label.
fn poppler_said(out: &std::process::Output) -> String {
    let said = String::from_utf8_lossy(&out.stderr);
    let line = said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("poppler could not read the PDF");
    line.strip_prefix("Command Line Error: ").unwrap_or(line).to_string()
}

/// Poppler's two programs, or why the pages cannot be drawn.
pub(crate) fn need_poppler() -> anyhow::Result<()> {
    anyhow::ensure!(
        crate::on_path("pdftoppm") && crate::on_path("pdfinfo"),
        "drawing the pages of a PDF needs pdftoppm and pdfinfo from poppler: install the package poppler-utils (poppler on Arch Linux)"
    );
    Ok(())
}

/// How many pages `pdf` has and how big they are. A PDF with a password, or one poppler cannot read, is an error with poppler's words.
pub(crate) fn pdf_info(pdf: &Path) -> anyhow::Result<PdfInfo> {
    let out = Command::new("pdfinfo").args(["-f", "1", "-l", "100000"]).arg(std::path::absolute(pdf)?).output()?;
    anyhow::ensure!(out.status.success(), "{}", poppler_said(&out));
    let info = parse_pdfinfo(&String::from_utf8_lossy(&out.stdout));
    anyhow::ensure!(info.pages > 0, "the PDF has no pages");
    Ok(info)
}

/// A folder of its own for the pictures `pdftoppm` writes, taken away again when this is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        use std::hash::{BuildHasher, Hasher};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        // The temporary folder is shared with other users, so its name is not one anyone can guess
        // (a process number and a count are): `RandomState` is seeded by the system. If the name is
        // taken all the same, a leftover or somebody else's, the next one is tried.
        let mut last = None;
        for _ in 0..32 {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u32(COUNT.fetch_add(1, Ordering::Relaxed));
            let dir = std::env::temp_dir().join(format!("rf-pdf-pages-{}-{:016x}", std::process::id(), hasher.finish()));
            let mut made = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
            match made.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into()))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Page `n` (from 1) of `pdf` drawn at `dpi` dots an inch, on white, as 8-bit RGBA.
fn draw_page(pdf: &Path, n: u32, dpi: u32, scratch: &Scratch) -> anyhow::Result<(u32, u32, Vec<u8>)> {
    let base = scratch.0.join("page");
    let page = n.to_string();
    let out = Command::new("pdftoppm")
        .args(["-png", "-singlefile", "-r", &dpi.to_string(), "-f", &page, "-l", &page])
        .arg(std::path::absolute(pdf)?)
        .arg(&base)
        .output()?;
    anyhow::ensure!(out.status.success(), "page {n}: {}", poppler_said(&out));
    let file = base.with_extension("png");
    let img = image::open(&file)?.into_rgba8();
    let _ = std::fs::remove_file(&file);
    let (w, h) = img.dimensions();
    Ok((w, h, img.into_raw()))
}

/// Page `n` (1 is the first) of `pdf` drawn `width` pixels wide, its height as the page's shape gives it, on white: what the
/// preview of a PDF shows (`look::pdf` in platform.rs). `pdftoppm` is asked for the width itself (`-scale-to-x`), not for a dpi.
pub(crate) fn render_page(pdf: &Path, n: u32, width: u32) -> anyhow::Result<image::RgbaImage> {
    let scratch = Scratch::new()?;
    let base = scratch.0.join("page");
    let page = n.to_string();
    let out = Command::new("pdftoppm")
        .args(["-png", "-singlefile", "-scale-to-x", &width.to_string(), "-scale-to-y", "-1", "-f", &page, "-l", &page])
        .arg(std::path::absolute(pdf)?)
        .arg(&base)
        .output()?;
    anyhow::ensure!(out.status.success(), "page {n}: {}", poppler_said(&out));
    Ok(image::open(base.with_extension("png"))?.into_rgba8())
}

/// The pages of each PDF of `sources` as pictures of `format`, one file a page, next to the PDF (`name-01.png`, `name-02.png`…),
/// as on Windows. `dpi` is the resolution the pages are drawn at (150 reads well on screen and in print); `options.max_side` can
/// make them smaller still. A PDF with a password, or one poppler cannot read, is an error for that file; the others go on. Needs
/// poppler's `pdftoppm` and `pdfinfo`; without them every file is an error that says so.
pub fn pdf_pages(
    sources: &[PathBuf],
    format: PictureFormat,
    options: &PictureOptions,
    dpi: u32,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u32, u32, &str) + Sync),
) -> Vec<PagesOutcome> {
    let tools = need_poppler();
    // read every PDF first: the work is told in pages, and a file that cannot be read is said at once
    let mut opened: Vec<(PathBuf, anyhow::Result<PdfInfo>)> = sources
        .iter()
        .map(|s| {
            let info = match &tools {
                Ok(()) => pdf_info(s),
                Err(e) => Err(anyhow::anyhow!("{e}")),
            };
            (s.clone(), info)
        })
        .collect();
    let total: u32 = opened.iter().map(|(_, p)| p.as_ref().map_or(0, |p| p.pages)).sum::<u32>().max(1);
    let mut done = 0u32;
    let mut out = Vec::new();
    for (source, info) in opened.drain(..) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let result = info.and_then(|info| {
            let dir = source.parent().ok_or_else(|| anyhow::anyhow!("{} has no folder", source.display()))?;
            let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "page".into());
            let digits = info.pages.to_string().len().max(2);
            let scratch = Scratch::new()?;
            let mut made = Vec::new();
            for i in 0..info.pages {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (w_pt, h_pt) = info.sizes.get(i as usize).copied().unwrap_or((612.0, 792.0));
                let (width, height, rgba) = draw_page(&source, i + 1, dpi_for(w_pt, h_pt, dpi), &scratch)?;
                let bytes = rf_convert::encode_picture(Picture { width, height, rgba: &rgba }, format, options)?;
                drop(rgba);
                made.push(rf_convert::write_new(dir, &format!("{stem}-{:0digits$}.{}", i + 1, format.ext()), &bytes)?);
                done += 1;
                progress(done, total, &name);
            }
            Ok(made)
        });
        out.push(PagesOutcome { source, result });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-topdf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn picture(path: &Path, w: u32, h: u32) {
        image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30])).save(path).unwrap();
    }

    #[test]
    fn pictures_become_the_pages_of_one_pdf_named_after_their_folder() {
        let d = folder("one");
        picture(&d.join("b.png"), 40, 30);
        picture(&d.join("a.jpg"), 30, 40);
        std::fs::write(d.join("broken.png"), b"not a picture").unwrap();
        let sources = vec![d.join("b.png"), d.join("broken.png"), d.join("a.jpg")];
        let made = pictures_to_pdf(&sources, &PictureOptions::default(), &AtomicBool::new(false), &|_, _, _| {}).unwrap().unwrap();
        assert_eq!(made.pages, 2);
        assert_eq!(made.skipped.len(), 1);
        assert_eq!(made.skipped[0].0, d.join("broken.png"));
        let name = d.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(made.path, d.join(format!("{name}.pdf")));
        assert!(std::fs::read(&made.path).unwrap().starts_with(b"%PDF"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn each_picture_can_be_a_pdf_of_its_own_and_nothing_is_replaced() {
        let d = folder("each");
        picture(&d.join("x.png"), 10, 10);
        std::fs::write(d.join("x.pdf"), b"already here").unwrap();
        let out = pictures_to_pdfs(&[d.join("x.png")], &PictureOptions::default(), &AtomicBool::new(false), &|_, _, _| {});
        let made = out[0].result.as_ref().unwrap();
        assert_ne!(made, &d.join("x.pdf"));
        assert_eq!(std::fs::read(d.join("x.pdf")).unwrap(), b"already here");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_cancelled_conversion_writes_nothing() {
        let d = folder("cancel");
        picture(&d.join("x.png"), 10, 10);
        let made = pictures_to_pdf(&[d.join("x.png")], &PictureOptions::default(), &AtomicBool::new(true), &|_, _, _| {}).unwrap();
        assert!(made.is_none());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_page_is_drawn_at_the_dpi_asked_until_it_is_too_big() {
        // A4 (595 x 842 pt) at 72 dpi is one pixel to the point, at 150 dpi 2.08
        assert_eq!(dpi_for(595.0, 842.0, 72), 72);
        assert_eq!(dpi_for(595.0, 842.0, 150), 150);
        // a poster 100 inch wide at 600 dpi would be 60000 px wide: brought down to the widest picture
        let dpi = dpi_for(7200.0, 3600.0, 600);
        assert!(f64::from(dpi) * 7200.0 / 72.0 <= f64::from(MAX_PAGE_WIDTH), "{dpi} dpi");
        // a square page 80 inch a side stays under the pixels all one picture may have
        let dpi = dpi_for(5760.0, 5760.0, 600);
        assert!((f64::from(dpi) * 80.0).powi(2) <= MAX_PAGE_PIXELS as f64, "{dpi} dpi");
        // nothing is ever asked of poppler at 0 dpi
        assert_eq!(dpi_for(595.0, 842.0, 0), 1);
    }

    #[test]
    fn pdfinfo_tells_the_pages_and_their_sizes() {
        let text = "Title:          a\nPages:          2\nPage    1 size: 595.276 x 841.89 pts (A4)\nPage    1 rot:  0\nPage    2 size: 612 x 792 pts (letter)\nPage size:      1 x 1 pts\n";
        let info = parse_pdfinfo(text);
        assert_eq!(info.pages, 2);
        assert_eq!(info.sizes, vec![(595.276, 841.89), (612.0, 792.0)]);
        assert_eq!(parse_pdfinfo("nothing useful").pages, 0);
        // a page turned a quarter (or three quarters) is drawn the other way up: pdfinfo gives its size from before the turn
        let turned = parse_pdfinfo("Pages: 3\nPage    1 size: 200 x 100 pts\nPage    1 rot:  90\nPage    2 size: 200 x 100 pts\nPage    2 rot:  180\nPage    3 size: 200 x 100 pts\nPage    3 rot:  270\n");
        assert_eq!(turned.sizes, vec![(100.0, 200.0), (200.0, 100.0), (100.0, 200.0)]);
    }

    fn coloured(path: &Path, w: u32, h: u32, rgb: [u8; 3]) {
        image::RgbImage::from_pixel(w, h, image::Rgb(rgb)).save(path).unwrap();
    }

    /// The colour in the middle of a page picture.
    fn middle(path: &Path) -> [u8; 3] {
        let img = image::open(path).unwrap().into_rgb8();
        img.get_pixel(img.width() / 2, img.height() / 2).0
    }

    fn near(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 12)
    }

    /// Needs poppler (pdftoppm and pdfinfo), as the feature does: where it is not installed the test has nothing to try.
    #[test]
    fn the_pages_of_a_pdf_come_out_as_one_picture_each() {
        if need_poppler().is_err() {
            eprintln!("poppler is not installed: skipped");
            return;
        }
        let d = folder("pages");
        coloured(&d.join("p1.png"), 80, 60, [200, 30, 30]);
        coloured(&d.join("p2.png"), 80, 60, [30, 200, 30]);
        coloured(&d.join("p3.png"), 60, 80, [30, 30, 200]);
        let sources = vec![d.join("p1.png"), d.join("p2.png"), d.join("p3.png")];
        let pdf = pictures_to_pdf(&sources, &PictureOptions::default(), &AtomicBool::new(false), &|_, _, _| {}).unwrap().unwrap().path;
        let stem = pdf.file_stem().unwrap().to_string_lossy().into_owned();
        let steps = std::sync::Mutex::new(Vec::new());
        let out = pdf_pages(&[pdf.clone()], PictureFormat::Png, &PictureOptions::default(), 72, &AtomicBool::new(false), &|done, total, _| {
            steps.lock().unwrap().push((done, total));
        });
        let files = out[0].result.as_ref().unwrap();
        assert_eq!(files, &vec![d.join(format!("{stem}-01.png")), d.join(format!("{stem}-02.png")), d.join(format!("{stem}-03.png"))]);
        assert!(near(middle(&files[0]), [200, 30, 30]), "{:?}", middle(&files[0]));
        assert!(near(middle(&files[1]), [30, 200, 30]), "{:?}", middle(&files[1]));
        assert!(near(middle(&files[2]), [30, 30, 200]), "{:?}", middle(&files[2]));
        // the third page is the tall one
        let third = image::open(&files[2]).unwrap();
        assert!(third.height() > third.width());
        assert_eq!(*steps.lock().unwrap(), vec![(1, 3), (2, 3), (3, 3)]);
        // nothing is replaced: drawn again, the pages get names of their own
        let again = pdf_pages(&[pdf], PictureFormat::Jpeg, &PictureOptions::default(), 72, &AtomicBool::new(false), &|_, _, _| {});
        assert_eq!(again[0].result.as_ref().unwrap().len(), 3);
        assert!(files.iter().all(|f| f.exists()));
        // and nothing is left behind in the temporary folder but the pictures asked for
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3 + 1 + 3 + 3);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_that_is_not_a_pdf_is_an_error_and_the_others_go_on() {
        if need_poppler().is_err() {
            eprintln!("poppler is not installed: skipped");
            return;
        }
        let d = folder("notpdf");
        coloured(&d.join("a.png"), 40, 40, [10, 10, 10]);
        let good = pictures_to_pdf(&[d.join("a.png")], &PictureOptions::default(), &AtomicBool::new(false), &|_, _, _| {}).unwrap().unwrap().path;
        std::fs::write(d.join("broken.pdf"), b"this is not a PDF").unwrap();
        let out = pdf_pages(&[d.join("broken.pdf"), good], PictureFormat::Png, &PictureOptions::default(), 72, &AtomicBool::new(false), &|_, _, _| {});
        assert_eq!(out.len(), 2);
        assert!(out[0].result.is_err());
        assert_eq!(out[1].result.as_ref().unwrap().len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_scratch_folder_is_its_own_and_goes_away() {
        let (a, b) = (Scratch::new().unwrap(), Scratch::new().unwrap());
        assert_ne!(a.0, b.0);
        assert!(a.0.is_dir() && b.0.is_dir());
        let (gone_a, gone_b) = (a.0.clone(), b.0.clone());
        drop((a, b));
        assert!(!gone_a.exists() && !gone_b.exists());
    }

    #[test]
    fn a_cancelled_pdf_conversion_writes_nothing() {
        let d = folder("pagescancel");
        std::fs::write(d.join("x.pdf"), b"%PDF-1.4").unwrap();
        let out = pdf_pages(&[d.join("x.pdf")], PictureFormat::Png, &PictureOptions::default(), 72, &AtomicBool::new(true), &|_, _, _| {});
        assert!(out.is_empty());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A PDF of one page of 200 x 100 points, turned a quarter, with the page filled red.
    fn turned_pdf(path: &Path) {
        let pdf = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
            3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Rotate 90/Contents 4 0 R>>endobj\n\
            4 0 obj<</Length 30>>stream\n1 0 0 rg 0 0 200 100 re f\nendstream\nendobj\ntrailer<</Root 1 0 R/Size 5>>\n%%EOF\n";
        std::fs::write(path, pdf).unwrap();
    }

    /// The colour in the middle of a picture `Pdf::render` gives (blue, green, red, alpha).
    fn middle_bgra(img: &crate::thumbs::Bgra) -> [u8; 3] {
        let at = ((img.height / 2 * img.width + img.width / 2) * 4) as usize;
        [img.data[at + 2], img.data[at + 1], img.data[at]]
    }

    /// Needs poppler, like the feature.
    #[test]
    fn the_preview_reads_a_pdf_page_by_page() {
        use crate::platform::look::pdf::{Pdf, MAX_WIDTH};
        if need_poppler().is_err() {
            eprintln!("poppler is not installed: skipped");
            return;
        }
        let d = folder("preview");
        coloured(&d.join("p1.png"), 80, 60, [200, 30, 30]);
        coloured(&d.join("p2.png"), 80, 60, [30, 200, 30]);
        coloured(&d.join("p3.png"), 60, 80, [30, 30, 200]);
        let sources = vec![d.join("p1.png"), d.join("p2.png"), d.join("p3.png")];
        let path = pictures_to_pdf(&sources, &PictureOptions::default(), &AtomicBool::new(false), &|_, _, _| {}).unwrap().unwrap().path;
        let pdf = Pdf::open(&path, None).unwrap();
        assert_eq!(pdf.page_count(), 3);
        // sizes in DIPs (96 to the inch): the points pdfinfo says, a third bigger
        let points = pdf_info(&path).unwrap().sizes;
        let (w, h) = pdf.page_size(0).unwrap();
        assert!((f64::from(w) - points[0].0 * 96.0 / 72.0).abs() < 0.01 && (f64::from(h) - points[0].1 * 96.0 / 72.0).abs() < 0.01);
        assert!((w / h - 80.0 / 60.0).abs() < 0.02, "{w} x {h}");
        let (w, h) = pdf.page_size(2).unwrap();
        assert!(h > w);
        assert!(pdf.page_size(3).is_err());
        // a page exactly as wide as asked for, in the shape of the page, with its colour (the pixels are blue, green, red, alpha)
        let first = pdf.render(0, 200).unwrap();
        assert_eq!(first.width, 200);
        assert!(first.height.abs_diff(150) <= 1, "{}", first.height);
        assert_eq!(first.data.len(), (first.width * first.height * 4) as usize);
        assert!(near(middle_bgra(&first), [200, 30, 30]), "{:?}", middle_bgra(&first));
        let second = pdf.render(1, 120).unwrap();
        assert!(near(middle_bgra(&second), [30, 200, 30]), "{:?}", middle_bgra(&second));
        let third = pdf.render(2, 100).unwrap();
        assert!(third.height > third.width);
        assert!(near(middle_bgra(&third), [30, 30, 200]), "{:?}", middle_bgra(&third));
        // too narrow and too wide a request are brought into the range, and a page that is not there is an error
        assert_eq!(pdf.render(0, 1).unwrap().width, 16);
        assert_eq!(pdf.render(0, MAX_WIDTH + 1000).unwrap().width, MAX_WIDTH);
        assert!(pdf.render(3, 200).is_err());
        // nothing is left behind in the temporary folder, and nothing next to the PDF
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3 + 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Needs poppler, like the feature.
    #[test]
    fn a_page_turned_a_quarter_has_the_shape_it_is_drawn_in() {
        use crate::platform::look::pdf::Pdf;
        if need_poppler().is_err() {
            eprintln!("poppler is not installed: skipped");
            return;
        }
        let d = folder("turned");
        turned_pdf(&d.join("t.pdf"));
        let pdf = Pdf::open(&d.join("t.pdf"), None).unwrap();
        // 200 x 100 points turned a quarter: standing, 100 wide and 200 high
        let (w, h) = pdf.page_size(0).unwrap();
        assert!(h > w && (w / h - 0.5).abs() < 0.01, "{w} x {h}");
        let img = pdf.render(0, 150).unwrap();
        assert_eq!((img.width, img.height), (150, 300));
        assert!(near(middle_bgra(&img), [255, 0, 0]), "{:?}", middle_bgra(&img));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Needs poppler, like the feature.
    #[test]
    fn a_pdf_that_cannot_be_opened_says_whether_it_has_a_password() {
        use crate::platform::look::pdf::{Pdf, PdfError};
        if need_poppler().is_err() {
            eprintln!("poppler is not installed: skipped");
            return;
        }
        let d = folder("preview-bad");
        std::fs::write(d.join("broken.pdf"), b"this is not a PDF").unwrap();
        let said = |r: anyhow::Result<Pdf>| r.err().and_then(|e| e.downcast::<PdfError>().ok());
        assert_eq!(said(Pdf::open(&d.join("broken.pdf"), None)), Some(PdfError::Unreadable));
        assert_eq!(said(Pdf::open(&d.join("missing.pdf"), None)), Some(PdfError::Unreadable));
        // a password is never put on poppler's command line, where other users of the computer could read it
        assert_eq!(said(Pdf::open(&d.join("broken.pdf"), Some("secret"))), Some(PdfError::Password));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
