//! The waveforms of the sounds in the grid (`sound_tiles`), kept in memory and in a file of ours, so that a folder of sounds is there at
//! once after a restart too.
//!
//! THE FILE. `waves.bin` in the folder of the program's local data: eight bytes that name its layout, then one record of a fixed size
//! per sound, written once the sound was read. A record is found by a hash of the sound's path, size and time, so a changed sound is
//! read again and nothing in the file is ever changed in place. The file can be deleted at any time.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Values kept per sound: more than the bars of all but the largest tile, which are then as many as this.
pub const PEAKS: usize = 150;
const MAGIC: &[u8; 8] = b"RFWAVES1";
/// The hash, the seconds, the peaks.
const RECORD: usize = 8 + 4 + PEAKS;
/// Past this (about 400,000 sounds) the file is started again.
const LARGEST: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub seconds: f32,
    pub peaks: Arc<[u8]>,
}

impl Kept {
    pub fn of(wave: &rf_player::Wave) -> Kept {
        Kept { seconds: wave.seconds as f32, peaks: wave.peaks.iter().map(|v| (v * 255.0).round() as u8).collect() }
    }
}

/// A sound that has no waveform is kept as one without: it is not opened again at each visit.
pub type Known = HashMap<u64, Option<Kept>>;

/// What a sound's waveform is kept under. The same at every start, which the hasher of the standard library does not promise.
pub fn key(path: &Path, size: u64, modified_ms: i64) -> u64 {
    let name = path.to_string_lossy().to_lowercase();
    let parts = name.bytes().chain(size.to_le_bytes()).chain(modified_ms.to_le_bytes());
    parts.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

pub fn file() -> Option<PathBuf> {
    rf_settings::local_data_dir().map(|d| d.join("waves.bin"))
}

/// Reads the file. Blocking. One that is not ours, or has grown past its limit, is started again; a record cut short by a power
/// failure is dropped, so that the next one begins where a record begins.
pub fn load(file: &Path) -> Known {
    let mut data = Vec::new();
    if std::fs::File::open(file).and_then(|mut f| f.read_to_end(&mut data)).is_err() {
        return Known::new();
    }
    if !data.starts_with(MAGIC) || data.len() as u64 > LARGEST {
        let _ = std::fs::remove_file(file);
        return Known::new();
    }
    let records = &data[MAGIC.len()..];
    let whole = records.len() - records.len() % RECORD;
    if whole != records.len() {
        let _ = std::fs::OpenOptions::new().write(true).open(file).and_then(|f| f.set_len((MAGIC.len() + whole) as u64));
    }
    records[..whole].chunks_exact(RECORD).map(from_record).collect()
}

/// Adds a sound to the file. Blocking.
pub fn save(file: &Path, key: u64, wave: Option<&Kept>) -> std::io::Result<()> {
    // (one writer at a time, so that the first eight bytes are written once)
    static WRITING: Mutex<()> = Mutex::new(());
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    let mut out = Vec::with_capacity(MAGIC.len() + RECORD);
    if f.metadata()?.len() == 0 {
        out.extend_from_slice(MAGIC);
    }
    out.extend_from_slice(&to_record(key, wave));
    f.write_all(&out)
}

fn to_record(key: u64, wave: Option<&Kept>) -> [u8; RECORD] {
    let mut r = [0u8; RECORD];
    r[..8].copy_from_slice(&key.to_le_bytes());
    // (a length below nothing: this sound has no waveform)
    r[8..12].copy_from_slice(&wave.map_or(-1.0, |w| w.seconds).to_le_bytes());
    if let Some(w) = wave {
        let n = w.peaks.len().min(PEAKS);
        r[12..12 + n].copy_from_slice(&w.peaks[..n]);
    }
    r
}

fn from_record(r: &[u8]) -> (u64, Option<Kept>) {
    let mut key = [0u8; 8];
    key.copy_from_slice(&r[..8]);
    let seconds = f32::from_le_bytes([r[8], r[9], r[10], r[11]]);
    let wave = (seconds >= 0.0).then(|| Kept { seconds, peaks: r[12..].into() });
    (u64::from_le_bytes(key), wave)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(v: u8) -> Kept {
        Kept { seconds: 2.5, peaks: vec![v; PEAKS].into() }
    }

    #[test]
    fn a_changed_sound_has_another_key() {
        let at = Path::new(r"D:\Sounds\Pop.wav");
        assert_eq!(key(at, 10, 5), key(Path::new(r"d:\sounds\pop.wav"), 10, 5));
        assert_ne!(key(at, 10, 5), key(at, 11, 5));
        assert_ne!(key(at, 10, 5), key(at, 10, 6));
        // (the same at every start, or the file would be of no use)
        assert_eq!(key(Path::new("a"), 0, 0), key(Path::new("a"), 0, 0));
    }

    #[test]
    fn waves_are_there_again_after_a_restart_and_a_cut_record_is_dropped() {
        let file = std::env::temp_dir().join(format!("rf-waves-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&file);
        assert!(load(&file).is_empty());
        save(&file, 1, Some(&wave(7))).unwrap();
        save(&file, 2, None).unwrap();
        std::fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(&[9; 40]).unwrap();
        assert_eq!(load(&file).len(), 2);
        save(&file, 3, Some(&wave(200))).unwrap();
        let known = load(&file);
        assert_eq!(known[&1], Some(wave(7)));
        assert_eq!(known[&2], None);
        assert_eq!(known[&3], Some(wave(200)));
        std::fs::write(&file, b"something else").unwrap();
        assert!(load(&file).is_empty());
        let _ = std::fs::remove_file(&file);
    }
}
