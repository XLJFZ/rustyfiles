//! The log file: what the app logs (warnings and errors unless `RUST_LOG` says otherwise) goes
//! to `rustyfiles.log` in the settings folder as well as to stderr, which a release build has
//! none of. The file is kept small: at 1 MB it becomes `rustyfiles.log.old` (replacing the
//! previous one) and a new file starts.
//!
//! A thread of its own writes the lines ([`Later`]). WHY: each line was written by the thread that logged it, the interface thread
//! too. On a disk that stood still for half a minute (a hard disk with a lot to write) one line held the window for as long.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

const MAX_BYTES: u64 = 1 << 20;
const NAME: &str = "rustyfiles.log";

/// Where the log is written (None without a settings folder).
pub fn path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join(NAME))
}

/// The file whose first line is the log filter when `RUST_LOG` is not set (`rf_app::dock=debug` and the like). WHY A FILE: the shell
/// host is started by the guard, which passes no `RUST_LOG` of ours, so a detailed log of the Windows shell needed a sign-out with the
/// variable set system-wide. `rustyfiles --shell-restart --log=<filter>` writes it and restarts the host; `--log=off` removes it.
const FILTER_FILE: &str = "log-filter.txt";

/// The filter from [`FILTER_FILE`]: its first line that is not empty and not a `#` comment, at most 500 characters.
pub fn filter_override() -> Option<String> {
    let text = std::fs::read_to_string(crate::settings::app_dir()?.join(FILTER_FILE)).ok()?;
    filter_from(&text)
}

fn filter_from(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).filter(|l| l.len() <= 500).map(str::to_string)
}

/// Writes the filter (`off` or an empty one removes the file).
pub fn set_filter_override(filter: &str) -> std::io::Result<()> {
    let dir = crate::settings::app_dir().ok_or_else(|| std::io::Error::other("no settings folder"))?;
    let file = dir.join(FILTER_FILE);
    let filter = filter.trim();
    if filter.is_empty() || filter == "off" {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::write(file, format!("{filter}\n"))
}

/// Lines waiting for the disk, in bytes at most. Past it new ones are left out and counted: a log never makes anybody wait.
const MOST_WAITING: usize = 1 << 20;
/// How long the end of the process waits for the last lines. A disk that stands still does not keep the process for longer.
const AT_THE_END: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Waiting {
    lines: Vec<Vec<u8>>,
    bytes: usize,
    left_out: u64,
    /// The thread has lines in hand that are not written yet.
    writing: bool,
}

#[derive(Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    /// There is something to write / everything is written.
    more: Condvar,
    done: Condvar,
}

impl Queue {
    // (a panic is logged too: never one more of them here)
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, line: &[u8]) {
        let mut w = self.lock();
        // (once one is left out so are the next, until the thread took what waits: the line that counts them stands in their place)
        if w.left_out > 0 || w.bytes + line.len() > MOST_WAITING {
            w.left_out += 1;
        } else {
            w.bytes += line.len();
            w.lines.push(line.to_vec());
        }
        drop(w);
        self.more.notify_one();
    }

    fn write_to(&self, mut out: impl Write) {
        let mut w = self.lock();
        loop {
            while w.lines.is_empty() && w.left_out == 0 {
                w.writing = false;
                self.done.notify_all();
                w = self.more.wait(w).unwrap_or_else(PoisonError::into_inner);
            }
            let Waiting { lines, left_out, .. } = std::mem::replace(&mut *w, Waiting { writing: true, ..Default::default() });
            drop(w);
            for line in &lines {
                let _ = out.write_all(line);
            }
            if left_out > 0 {
                let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ");
                let _ = out.write_all(format!("[{now} WARN  rf_app::logfile] {left_out} lines left out: the log could not be written as fast as it came\n").as_bytes());
            }
            let _ = out.flush();
            w = self.lock();
        }
    }

    /// Waits until everything is written, `limit` at most; whether it is.
    fn wait(&self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        let mut w = self.lock();
        while w.writing || !w.lines.is_empty() || w.left_out > 0 {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            w = self.done.wait_timeout(w, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }
}

/// The log's target: takes a line and goes on, a thread writes it. The lines keep their order, and their time is the one they were
/// made at (env_logger puts it in before the line comes here).
pub struct Later(Arc<Queue>);

/// The queue of this process's log, for [`flush`].
static LOG: OnceLock<Arc<Queue>> = OnceLock::new();
const THREAD: &str = "rf-log";

impl Later {
    /// The log of this process. (The file is opened by the thread too.)
    pub fn new() -> Box<dyn Write + Send> {
        let path = path();
        match Later::over(move || Tee::at(path)) {
            Ok(l) => {
                let _ = LOG.set(l.0.clone());
                Box::new(l)
            }
            // (no thread to be had: written by whoever logs, as it was)
            Err(_) => Box::new(Tee::new()),
        }
    }

    fn over<W: Write>(target: impl FnOnce() -> W + Send + 'static) -> std::io::Result<Later> {
        let q = Arc::new(Queue::default());
        let mine = q.clone();
        std::thread::Builder::new().name(THREAD.into()).spawn(move || mine.write_to(target()))?;
        Ok(Later(q))
    }
}

impl Write for Later {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.add(buf);
        Ok(buf.len())
    }

    /// Nothing: env_logger asks after every line. The end of the process calls [`flush`].
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Waits for the lines that are not in the file yet, [`AT_THE_END`] at most: before the process ends, and at a panic (which ends it).
pub fn flush() {
    // (a panic of the thread itself would wait for itself)
    if let Some(q) = LOG.get().filter(|_| std::thread::current().name() != Some(THREAD)) {
        q.wait(AT_THE_END);
    }
}

/// `std::process::exit` with the last lines of the log written: it ends the other threads at once.
pub fn exit(code: i32) -> ! {
    flush();
    std::process::exit(code)
}

/// Writes to stderr and to the log file. Lines are appended whole, so several rustyfiles
/// processes can share the file.
pub struct Tee {
    file: Option<File>,
    path: Option<PathBuf>,
    written: u64,
    /// Also to stderr (off in the test, which writes a megabyte).
    echo: bool,
}

impl Tee {
    pub fn new() -> Tee {
        Tee::at(path())
    }

    fn at(path: Option<PathBuf>) -> Tee {
        let mut t = Tee { file: None, path, written: 0, echo: true };
        t.open();
        t
    }

    fn open(&mut self) {
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // a full file is put aside first (also one left full by another process)
        if std::fs::metadata(path).is_ok_and(|m| m.len() >= MAX_BYTES) {
            let old = path.with_extension("log.old");
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(path, &old);
        }
        self.file = OpenOptions::new().create(true).append(true).open(path).ok();
        self.written = self.file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
    }
}

impl Default for Tee {
    fn default() -> Self {
        Self::new()
    }
}

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.echo {
            let _ = std::io::stderr().write_all(buf);
        }
        if let Some(f) = &mut self.file {
            if f.write_all(buf).is_ok() {
                self.written += buf.len() as u64;
            }
        }
        if self.written >= MAX_BYTES && buf.ends_with(b"\n") {
            self.file = None;
            self.open();
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        if let Some(f) = &mut self.file {
            let _ = f.flush();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk that stands still until it is told to go on; what it wrote.
    struct Stuck(std::sync::mpsc::Receiver<()>, Arc<Mutex<Vec<u8>>>);

    impl Write for Stuck {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.recv(); // (an error once the sender is gone: it goes on for good)
            self.1.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn stuck() -> (std::sync::mpsc::Sender<()>, Arc<Mutex<Vec<u8>>>, Later) {
        let (go, wait) = std::sync::mpsc::channel();
        let out = Arc::new(Mutex::new(Vec::new()));
        let target = Stuck(wait, out.clone());
        (go, out, Later::over(move || target).unwrap())
    }

    /// The window stood still for as long as the disk did: the interface thread wrote its own lines.
    #[test]
    fn a_disk_that_stands_still_does_not_hold_who_logs() {
        let (go, out, mut log) = stuck();
        let (told, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for i in 0..100 {
                writeln!(log, "line {i}").unwrap();
                log.flush().unwrap();
            }
            let _ = told.send(log);
        });
        let log = heard.recv_timeout(Duration::from_secs(10)).expect("the one who logs waits for the disk");
        assert!(out.lock().unwrap().is_empty());
        assert!(!log.0.wait(Duration::from_millis(50)), "the end of the process does not wait for good either");
        drop(go);
        assert!(log.0.wait(Duration::from_secs(10)));
        let want: String = (0..100).map(|i| format!("line {i}\n")).collect();
        assert_eq!(String::from_utf8(out.lock().unwrap().clone()).unwrap(), want);
    }

    #[test]
    fn lines_past_the_limit_are_counted_in_their_place() {
        let (go, out, mut log) = stuck();
        let line = [&[b'x'; 1023][..], b"\n"].concat();
        log.write_all(b"first\n").unwrap();
        // (the thread has the first line in hand)
        while !log.0.lock().lines.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..MOST_WAITING / 1024 + 3 {
            log.write_all(&line).unwrap();
        }
        // (a short one would fit, but it would stand before the ones left out)
        log.write_all(b"short\n").unwrap();
        drop(go);
        assert!(log.0.wait(Duration::from_secs(10)));
        log.write_all(b"last\n").unwrap();
        assert!(log.0.wait(Duration::from_secs(10)));
        let text = String::from_utf8(out.lock().unwrap().clone()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 1 + MOST_WAITING / 1024 + 2);
        assert_eq!((lines[0], lines[lines.len() - 1]), ("first", "last"));
        assert!(lines[lines.len() - 2].contains("] 4 lines left out"), "{}", lines[lines.len() - 2]);
    }

    #[test]
    fn the_filter_file_gives_its_first_real_line() {
        assert_eq!(filter_from("# a comment\n\n  warn,rf_app::dock=debug  \nignored\n").as_deref(), Some("warn,rf_app::dock=debug"));
        assert_eq!(filter_from(""), None);
        assert_eq!(filter_from("# only a comment\n"), None);
        assert_eq!(filter_from(&"x".repeat(501)), None, "a runaway file is not a filter");
    }

    /// A full log is put aside as `.old` and a new one starts; lines are never lost in between.
    #[test]
    fn a_full_log_is_put_aside() {
        let dir = std::env::temp_dir().join(format!("rf-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(NAME);
        let mut t = Tee { file: None, path: Some(path.clone()), written: 0, echo: false };
        t.open();
        let line = format!("{}\n", "x".repeat(1023));
        for _ in 0..1024 {
            t.write_all(line.as_bytes()).unwrap();
        }
        // exactly 1 MB written: the file was put aside, the next line starts a new one
        t.write_all(b"after\n").unwrap();
        t.flush().unwrap();
        assert_eq!(std::fs::metadata(dir.join("rustyfiles.log.old")).unwrap().len(), MAX_BYTES);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "after\n");
        drop(t);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
