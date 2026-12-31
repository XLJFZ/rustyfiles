//! What HyperDownload has finished: the "Finished" list of the Downloads page (`downloads_view.rs`). rustyfiles keeps it itself (the
//! add-on forgets a download once rustyfiles has taken its result), in `<local data>\hyperdownload-history.json`, newest first, at
//! most [`MAX`] entries. A download's card writes its entry when the file is complete (`hyperdownload::download_source`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// The most entries kept.
const MAX: usize = 500;

/// Bumped at every change: a page that drew the list at another number reads it again.
static GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// What the row shows: the file's name, or a torrent's name.
    pub name: String,
    /// The file, or a torrent's folder (or its single file).
    pub path: PathBuf,
    /// Its size in bytes when it finished.
    pub size: u64,
    /// Where it came from: the link, or the `.torrent` file (shown on hover).
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub torrent: bool,
    /// When it finished (milliseconds since 1970, UTC).
    pub finished_ms: i64,
}

fn file() -> Option<PathBuf> {
    crate::settings::local_data_dir().map(|d| d.join("hyperdownload-history.json"))
}

/// The list's change counter.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The entries, newest first.
pub fn load() -> Vec<Entry> {
    file().and_then(|f| read(&f)).unwrap_or_default()
}

/// The list in `f`: empty when there is no file yet, `None` when it is there and cannot be read just now. A file that is no list any
/// more is kept beside it: the next download would write over it.
fn read(f: &Path) -> Option<Vec<Entry>> {
    match std::fs::read(f) {
        Ok(b) => Some(serde_json::from_slice(&b).unwrap_or_else(|_| {
            let _ = std::fs::copy(f, f.with_extension("json.broken"));
            Vec::new()
        })),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
        Err(_) => None,
    }
}

/// Puts the list into `f`: the new file is on the disk before it takes the old one's place, or a power cut right after a download
/// left an empty list. Tried again for a moment while another program holds the old one.
fn write(f: &Path, list: &[Entry]) -> std::io::Result<()> {
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = f.with_extension("json.tmp");
    let mut out = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut out, &serde_json::to_vec_pretty(list)?)?;
    out.sync_all()?;
    drop(out);
    let mut tries = 0;
    while let Err(e) = std::fs::rename(&tmp, f) {
        tries += 1;
        if tries == 4 {
            return Err(e);
        }
        std::thread::sleep(std::time::Duration::from_millis(30 * tries));
    }
    Ok(())
}

/// Reads the list, changes it and writes it again, one change at a time: two downloads that finished together each read the old list,
/// and the second one wrote the first one away. A list that cannot be read just now is left as it is.
fn change(f: &Path, how: impl FnOnce(Vec<Entry>) -> Vec<Entry>) {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let written = read(f).ok_or_else(|| std::io::Error::other("it could not be read")).and_then(|list| write(f, &how(list)));
    if let Err(e) = written {
        log::warn!("the list of finished downloads was not changed: {e}");
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// `list` with `e` put first: an older entry for the same file goes, and the list keeps at most [`MAX`].
pub fn with_entry(mut list: Vec<Entry>, e: Entry) -> Vec<Entry> {
    list.retain(|o| o.path != e.path);
    list.insert(0, e);
    list.truncate(MAX);
    list
}

/// Adds a finished download.
pub fn record(e: Entry) {
    let Some(f) = file() else { return };
    change(&f, |list| with_entry(list, e));
}

/// Takes one file off the list (the file itself stays).
pub fn forget(path: &Path) {
    let Some(f) = file() else { return };
    change(&f, |mut list| {
        list.retain(|e| e.path != path);
        list
    });
}

/// Empties the list (the files stay).
pub fn clear() {
    let Some(f) = file() else { return };
    change(&f, |_| Vec::new());
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(path: &str, at: i64) -> Entry {
        Entry { name: path.into(), path: PathBuf::from(path), size: 1, source: String::new(), torrent: false, finished_ms: at }
    }

    #[test]
    fn the_newest_comes_first_and_a_file_is_listed_once() {
        let list = with_entry(with_entry(Vec::new(), e("a", 1)), e("b", 2));
        assert_eq!(list.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        let list = with_entry(list, e("a", 3));
        assert_eq!(list.iter().map(|x| (x.name.as_str(), x.finished_ms)).collect::<Vec<_>>(), [("a", 3), ("b", 2)]);
        let many = (0..MAX + 10).fold(Vec::new(), |l, i| with_entry(l, e(&i.to_string(), i as i64)));
        assert_eq!(many.len(), MAX);
        assert_eq!(many[0].name, (MAX + 9).to_string());
    }

    #[test]
    fn downloads_that_finish_together_are_all_listed() {
        let dir = std::env::temp_dir().join(format!("rf-hd-history-{}", std::process::id()));
        let f = dir.join("hyperdownload-history.json");
        std::thread::scope(|s| {
            for i in 0..16 {
                let f = &f;
                s.spawn(move || change(f, |list| with_entry(list, e(&i.to_string(), i))));
            }
        });
        assert_eq!(read(&f).unwrap().len(), 16);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_list_is_kept_beside_the_new_one() {
        let dir = std::env::temp_dir().join(format!("rf-hd-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("hyperdownload-history.json");
        std::fs::write(&f, b"[{\"name\": \"a").unwrap();
        change(&f, |list| with_entry(list, e("b", 1)));
        assert_eq!(read(&f).unwrap().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!(std::fs::read(dir.join("hyperdownload-history.json.broken")).unwrap(), b"[{\"name\": \"a");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
