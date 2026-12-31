//! A PNG file as Windows' decoder reads it, fetched a megabyte at a time.
//!
//! WHY: the decoder asks for 2 to 4 KB of the file at a time, and before the first pixel it walks over the whole file from block to
//! block, a few bytes each. The disk is asked for every one of those pieces when the file is not in the file cache yet: a 16-bit 4K
//! PNG of 40 MB took 25,000 reads and 788 ms from an SSD, and takes 119 reads and 159 ms this way. JPEGs are read in big pieces
//! already. TIFFs are left to the decoder: they gain on an SSD, but on a hard disk they came out slower like this.
//!
//! Not the whole file in memory: that is as quick, but holds up to all of the file for one small picture, and reads a damaged file to
//! its end before the decoder may refuse it.

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::path::Path;
use std::sync::Mutex;

use windows::Win32::Foundation::{E_NOTIMPL, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION, STG_E_INVALIDPOINTER};
use windows::Win32::System::Com::{
    ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END,
    STREAM_SEEK_SET,
};
use windows::core::{HRESULT, Ref, implement};

/// How much is read at a time.
const PIECE: u64 = 1 << 20;

/// Whether the decoder of this kind of file asks for so little at a time that reading ahead helps.
pub(super) fn helps(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

struct Held {
    /// Where the decoder reads next.
    pos: u64,
    /// The piece of the file in memory, and where it starts.
    start: u64,
    piece: Vec<u8>,
}

#[implement(IStream)]
pub(super) struct ReadAhead {
    file: File,
    len: u64,
    held: Mutex<Held>,
}

impl ReadAhead {
    pub(super) fn stream(file: File) -> std::io::Result<IStream> {
        let len = file.metadata()?.len();
        Ok(Self { file, len, held: Mutex::new(Held { pos: 0, start: 0, piece: Vec::new() }) }.into())
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fills `out` from where the decoder stands; less only at the end of the file.
    fn fill(&self, out: &mut [u8]) -> std::io::Result<usize> {
        let held = &mut *self.held();
        let mut done = 0;
        while done < out.len() && held.pos < self.len {
            let at = held.pos.checked_sub(held.start).filter(|at| *at < held.piece.len() as u64);
            let Some(at) = at else {
                held.piece.resize(PIECE.min(self.len - held.pos) as usize, 0);
                let got = self.file.seek_read(&mut held.piece, held.pos);
                // (nothing is held after a failed read: the next one asks the disk again)
                held.piece.truncate(*got.as_ref().unwrap_or(&0));
                held.start = held.pos;
                if got? == 0 {
                    break; // cut shorter since it was opened
                }
                continue;
            };
            let there = &held.piece[at as usize..];
            let n = there.len().min(out.len() - done);
            out[done..done + n].copy_from_slice(&there[..n]);
            done += n;
            held.pos += n as u64;
        }
        Ok(done)
    }
}

#[allow(non_snake_case)]
impl ISequentialStream_Impl for ReadAhead_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, read: *mut u32) -> HRESULT {
        if pv.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        // SAFETY: the caller gives `cb` bytes to write to (ISequentialStream::Read); zeroed first, they need not hold anything yet.
        let out = unsafe {
            std::ptr::write_bytes(pv as *mut u8, 0, cb as usize);
            std::slice::from_raw_parts_mut(pv as *mut u8, cb as usize)
        };
        let got = self.fill(out);
        if !read.is_null() {
            // SAFETY: a place for the count, when it is given.
            unsafe { *read = *got.as_ref().unwrap_or(&0) as u32 };
        }
        match got {
            Ok(n) if n == cb as usize => S_OK,
            Ok(_) => S_FALSE,
            Err(e) => windows::core::Error::from(e).code(),
        }
    }
    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

#[allow(non_snake_case)]
impl IStream_Impl for ReadAhead_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, to: *mut u64) -> windows::core::Result<()> {
        let mut held = self.held();
        let base = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => held.pos,
            STREAM_SEEK_END => self.len,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        held.pos = base.checked_add_signed(by).ok_or(STG_E_INVALIDFUNCTION)?;
        if !to.is_null() {
            // SAFETY: a place for the new position, when it is given.
            unsafe { *to = held.pos };
        }
        Ok(())
    }
    fn Stat(&self, stat: *mut STATSTG, _: &STATFLAG) -> windows::core::Result<()> {
        if stat.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        // SAFETY: the caller's own structure to fill; it has no name in it, which the caller would have to free.
        unsafe { *stat = STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.len, ..Default::default() } };
        Ok(())
    }
    fn SetSize(&self, _: u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Revert(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Clone(&self) -> windows::core::Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the decoder asks for, over the edge of a piece, backwards, past the end, it gets what is in the file.
    #[test]
    fn any_order_of_reads_gives_the_bytes_of_the_file() {
        let path = std::env::temp_dir().join(format!("rf-ahead-{}.png", std::process::id()));
        let bytes: Vec<u8> = (0..PIECE as u32 * 2 + 777).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let stream = ReadAhead::stream(File::open(&path).unwrap()).unwrap();
        let len = bytes.len();
        for (at, n) in [(0, 8), (PIECE as usize - 3, 10), (5, 100), (0, len), (len - 4, 50), (len + 9, 10), (PIECE as usize, 1)] {
            let (mut out, mut got) = (vec![1u8; n], 0);
            unsafe {
                stream.Seek(at as i64, STREAM_SEEK_SET, None).unwrap();
                let answer = stream.Read(out.as_mut_ptr().cast(), n as u32, Some(&mut got));
                let want = &bytes[at.min(len)..(at + n).min(len)];
                assert_eq!(&out[..got as usize], want, "{n} from {at}");
                assert_eq!(answer, if want.len() == n { S_OK } else { S_FALSE });
            }
        }
        let mut end = 0;
        unsafe {
            stream.Seek(-1, STREAM_SEEK_END, Some(&mut end)).unwrap();
            assert_eq!(end, len as u64 - 1);
            assert!(stream.Seek(-(len as i64), STREAM_SEEK_CUR, None).is_err(), "before the start");
        }
        drop(stream);
        std::fs::remove_file(&path).unwrap();
    }

    /// The picture is the one the decoder makes when it reads the file itself; a file cut in the middle ends the same way.
    #[test]
    fn the_picture_is_the_one_windows_reads_itself() {
        use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory, WICDecodeMetadataCacheOnDemand};
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
        use std::os::windows::io::AsRawHandle;
        crate::shell::ensure_com();
        let dir = std::env::temp_dir().join(format!("rf-ahead-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let picture = image::RgbImage::from_fn(900, 700, |x, y| image::Rgb([(x * 7 ^ y * 13) as u8, (x * y >> 3) as u8, (x ^ y) as u8]));
        picture.save(dir.join("a.png")).unwrap();
        let bytes = std::fs::read(dir.join("a.png")).unwrap();
        std::fs::write(dir.join("cut.png"), &bytes[..bytes.len() / 2]).unwrap();
        for name in ["a.png", "cut.png"] {
            assert!(helps(&dir.join(name)));
            let pixels = |ours: bool| unsafe {
                let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
                let file = File::open(dir.join(name)).unwrap();
                let decoder = if ours {
                    factory.CreateDecoderFromStream(&ReadAhead::stream(file.try_clone().unwrap()).unwrap(), std::ptr::null(), WICDecodeMetadataCacheOnDemand)
                } else {
                    factory.CreateDecoderFromFileHandle(file.as_raw_handle() as usize, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
                }
                .map_err(|e| e.code())?;
                let frame = decoder.GetFrame(0).map_err(|e| e.code())?;
                let mut data = vec![0u8; 900 * 700 * 3];
                frame.CopyPixels(std::ptr::null(), 900 * 3, &mut data).map(|()| data).map_err(|e| e.code())
            };
            assert!(pixels(true) == pixels(false), "{name}");
            assert!(name == "cut.png" || pixels(true).is_ok(), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
