//! The start-up programs, when rustyfiles is the Windows shell. Explorer starts at every sign-in what the user has set to start with
//! Windows (the Run keys, RunOnce, the Startup folders), skipping what Task Manager's Startup tab switched off. With rustyfiles as
//! the shell nobody did: enabled programs never started (graphics driver helpers among them, issue 812), and what did start, started
//! itself through a task or a service of its own (issue 1285: "some apps I disabled open, some enabled ones don't").
//!
//! The list, the plan and the run are `rf_win::startup` (see docs/shell-startup.md). This file only decides WHEN: once per sign-in,
//! in a host the guard started as the Windows shell, after its windows exist, on a thread of its own. Three locks keep it from
//! starting anything twice: the guard's variable (a dock the file manager started, or one started by hand beside Explorer, never
//! runs it), `ShellModeToken::detect` (no Explorer runs in this session: Explorer would have started them itself), and the
//! sign-in marker (a host the guard restarts after a crash does not start the list again).
//!
//! The decisions and results go to `shell-startup.log` in the app's data folder, with the programs' names (the user's own log);
//! rustyfiles.log gets only the counts.

use std::io::Write as _;

use rf_win::startup::{self, FileSessionMarker, RegistryRunOnce, ShellLauncher, ShellModeToken, ThreadPacer};

/// The log of the last run, in the app's data folder.
pub const LOG_FILE: &str = "shell-startup.log";

/// Starts the run on a thread of its own. Call only in a host the guard started as the Windows shell (`shellhost::ready::VAR` is set).
/// `ready` is sent on when the host's windows exist: ordinary programs wait for that and for the settle time, so that a program
/// that starts in the tray finds the shell there (the plan's `WaitShellReady`, issue 2952).
pub fn run_once_per_sign_in(ready: Option<std::sync::mpsc::Receiver<()>>) {
    let spawned = std::thread::Builder::new().name("start-up programs".into()).spawn(move || {
        let token = match ShellModeToken::detect() {
            Ok(t) => t,
            Err(why) => {
                log::info!("shell: the start-up programs are not started by rustyfiles: {why:?}");
                return;
            }
        };
        let Some(dir) = crate::settings::local_data_dir() else {
            log::warn!("shell: the start-up programs were not started: no data folder to remember this sign-in in");
            return;
        };
        // The memory of the sign-in lives with the settings, not in the install folder: installing over rustyfiles with its Setup
        // empties %LOCALAPPDATA%\rustyfiles, and the next host started every start-up program again (the user, 2026-12-25, after a
        // local package). A memory left there by an older version is carried over once.
        let keep = crate::settings::app_dir().unwrap_or_else(|| dir.clone());
        let file = FileSessionMarker::FILE_NAME;
        if !keep.join(file).exists() && dir.join(file).exists() {
            let _ = std::fs::create_dir_all(&keep);
            let _ = std::fs::copy(dir.join(file), keep.join(file));
        }
        // (without a memory of the sign-in a host the guard restarts would start everything a second time: better none)
        let Some(mut marker) = FileSessionMarker::for_this_sign_in(&keep) else {
            log::warn!("shell: the start-up programs were not started: this sign-in could not be told apart from the next one");
            return;
        };
        let entries = startup::list();
        let plan = startup::plan::shell_plan(&entries, startup::session_options(), rf_win::desktop::wallhost::is_running());
        let mut launcher = ShellLauncher::new(&token);
        let mut store = RegistryRunOnce::new(&token);
        // (the host sends on `ready` once its windows exist; until then, and for the limit, the shell counts as not ready)
        let mut pacer = ThreadPacer::new(ready, None);
        match startup::run_session(&entries, &plan, &mut launcher, &mut store, &mut pacer, &mut marker) {
            None => log::info!("shell: the start-up programs ran already in this sign-in"),
            Some(report) => {
                log::info!(
                    "shell: start-up programs: {} listed, {} started, {} failed{} (details in {LOG_FILE})",
                    entries.len(),
                    report.launched(),
                    report.failed(),
                    if report.stopped_early { ", stopped early" } else { "" }
                );
                let text = report.log_lines(&entries).join("\r\n");
                let written = std::fs::File::create(dir.join(LOG_FILE)).and_then(|mut f| f.write_all(text.as_bytes()));
                if let Err(e) = written {
                    log::warn!("shell: {LOG_FILE} could not be written: {e}");
                }
            }
        }
    });
    if let Err(e) = spawned {
        log::warn!("shell: the start-up programs' thread did not start: {e}");
    }
}
