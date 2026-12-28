//! Shared Windows launch path for toolbar commands and file drops.

#[cfg(windows)]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use gpui::{App, Window};

use crate::i18n::tx;

#[cfg(windows)]
pub(crate) fn split_arguments(text: &str) -> anyhow::Result<Vec<OsString>> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::UI::Shell::CommandLineToArgvW;
    use windows::core::PCWSTR;

    // Windows parses argv[0] differently, so supply a dummy executable name.
    anyhow::ensure!(!text.contains('\0'), "Invalid command arguments");
    let line = format!("program {text}");
    let wide: Vec<u16> = OsStr::new(&line).encode_wide().chain([0]).collect();
    let mut count = 0;
    unsafe {
        let argv = CommandLineToArgvW(PCWSTR(wide.as_ptr()), &mut count);
        if argv.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let args = std::slice::from_raw_parts(argv, count as usize).iter().skip(1)
            .map(|p| OsString::from_wide(p.as_wide())).collect();
        let _ = LocalFree(Some(HLOCAL(argv.cast())));
        Ok(args)
    }
}

#[cfg(not(windows))]
pub(crate) fn split_arguments(text: &str) -> anyhow::Result<Vec<OsString>> {
    anyhow::ensure!(!text.contains('\0'), "Invalid command arguments");
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in text.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    args.push(OsString::from(std::mem::take(&mut cur)));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        args.push(OsString::from(cur));
    }
    Ok(args)
}

/// One argument for [`launch`]: text the user wrote in the command, or a path rustyfiles put in (a selected file, the folder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Arg {
    Text(OsString),
    Path(OsString),
}

/// A path for cmd.exe, in double quotes: inside them `(`, `)` and spaces are plain characters (issue 1290: "a(bc).txt" was refused).
/// The characters that would still end the quoted text or reach cmd's own parsing inside it are refused before this (`"`, `%`, `!`,
/// `^`, `&`, `|`, `<`, `>`, line breaks). A path ending in a backslash (a drive root, `C:\`) gets a second one, so that a program
/// cmd starts with it does not read `\"` as an escaped quote.
#[cfg(windows)]
fn quoted_for_cmd(path: &OsStr) -> OsString {
    let mut q = OsString::from("\"");
    q.push(path);
    if path.to_string_lossy().ends_with('\\') {
        q.push("\\");
    }
    q.push("\"");
    q
}

pub(crate) fn accepts_program(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["exe", "com", "bat", "cmd", "lnk"].iter().any(|ext| e.eq_ignore_ascii_case(ext)))
}

/// Whether files dropped on `path` go to its type's drop handler, as Explorer gives them (a Python script runs with them, a zip takes
/// them in; issue 865). Programs and shortcuts are not asked here: [`accepts_program`] starts them itself. Remembered per extension
/// for a minute: every row of the list asks while it is drawn, and a type installed meanwhile is seen soon enough.
pub(crate) fn takes_drops(path: &Path) -> bool {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    static SEEN: OnceLock<Mutex<HashMap<String, (bool, Instant)>>> = OnceLock::new();
    let Some(ext) = path.extension().map(|e| e.to_string_lossy().to_lowercase()) else { return false };
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|p| p.into_inner());
    if let Some(&(yes, at)) = seen.get(&ext)
        && at.elapsed() < Duration::from_secs(60)
    {
        return yes;
    }
    let yes = rf_win::fileactions::has_drop_handler(path);
    seen.insert(ext, (yes, Instant::now()));
    yes
}

/// Starts an executable or a batch script, or returns the directory a shortcut points to.
/// Run off the UI thread. Paths are passed as individual arguments.
pub(crate) fn launch(program: PathBuf, arguments: Vec<Arg>, folder: Option<PathBuf>) -> anyhow::Result<Option<PathBuf>> {
    #[cfg(windows)]
    use std::os::windows::process::CommandExt as _;
    let uses_paths = arguments.iter().any(|a| matches!(a, Arg::Path(_)));
    let (exe, existing, working_dir) = if program.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
        let shortcut = rf_win::shortcut::resolve(&program)?;
        if shortcut.target.is_dir() {
            return Ok(Some(shortcut.target));
        }
        (shortcut.target, split_arguments(&shortcut.args)?, Some(shortcut.working_dir))
    } else {
        (program, Vec::new(), None)
    };
    anyhow::ensure!(exe.is_absolute() && accepts_program(&exe) && rf_win::runfind::is_program_file(&exe),
        "{}", tx("Program bulunamadı.", "Program not found."));
    // Command can quote paths for an executable or a batch file. Explicit shell command
    // evaluation has its own syntax and must not interpret characters from filenames: cmd gets
    // the paths in double quotes, and a path with a character that would reach cmd's parsing
    // even there is refused.
    let to_cmd = exe.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("cmd"));
    if uses_paths && to_cmd {
        anyhow::ensure!(
            !arguments.iter().any(|a| matches!(a, Arg::Path(p) if p.to_string_lossy().contains(['&', '|', '<', '>', '^', '%', '!', '"', '\r', '\n']))),
            "{}", tx("Bu bağımsız değişkenleri doğrudan bir .bat veya .cmd dosyasına verin.", "Pass these arguments directly to a .bat or .cmd file."));
    }
    if uses_paths && exe.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("powershell") || s.eq_ignore_ascii_case("pwsh")) {
        let all: Vec<String> = existing
            .iter()
            .cloned()
            .chain(arguments.iter().map(|a| match a {
                Arg::Text(t) | Arg::Path(t) => t.clone(),
            }))
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        anyhow::ensure!(rf_core::launchguard::powershell_runs_a_file(&all), "{}", tx("Dosya yollarını geçirmek için PowerShell -File kullanın.", "Use PowerShell -File to pass file paths."));
    }
    if arguments.iter().any(|a| matches!(a, Arg::Path(p) if rf_core::launchguard::splits_terminal(&exe, &p.to_string_lossy()))) {
        anyhow::bail!("{}", tx("Adında noktalı virgül olan bir yol Windows Terminal'e verilemez.", "A path with a semicolon in its name cannot be passed to Windows Terminal."));
    }
    let mut command = std::process::Command::new(&exe);
    command.args(existing);
    for a in arguments {
        match a {
            #[cfg(windows)]
            Arg::Path(p) if to_cmd => {
                command.raw_arg(quoted_for_cmd(&p));
            }
            Arg::Text(t) | Arg::Path(t) => {
                command.arg(t);
            }
        }
    }
    if let Some(dir) = working_dir.filter(|p| p.is_dir()).or(folder).or_else(|| exe.parent().map(Path::to_path_buf)) {
        command.current_dir(dir);
    }
    // (a console program dropped on from the desktop showed nothing: issue 5824)
    #[cfg(windows)]
    rf_win::stdhandles::drop_null_std_handles();
    match command.spawn() {
        Ok(_) => Ok(None),
        // a program that runs only as administrator: Windows asks, as for a double click (issue 7234). Not for a script: a
        // batch file's arguments are quoted safely by the start above only.
        #[cfg(windows)]
        Err(e) if rf_win::shell::needs_elevation(&e) && exe.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && !to_cmd => {
            let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            let dir = command.get_current_dir().unwrap_or(Path::new("")).to_path_buf();
            rf_win::shell::run_elevated(&exe, &args, &dir)?;
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn launch_error(error: anyhow::Error, window: &mut Window, cx: &mut App) {
    crate::prompt::notice(tx("Program başlatılamadı", "Could not start the program"), error.to_string(), window, cx);
}

#[cfg(test)]
mod tests {
    use super::{Arg, launch};

    /// Issue 1290: `cmd /c ... {selection}` with "a(bc).txt" was refused. The path goes to cmd in quotes now, where the parentheses
    /// and the space are plain; a path with a character cmd would still act on, even in quotes, is refused as before.
    #[test]
    fn cmd_gets_a_path_with_parentheses_in_quotes_and_still_refuses_an_ampersand() {
        let dir = std::env::temp_dir().join(format!("rf-cmd-paren-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("a (bc).txt");
        let output = dir.join("out (1).txt");
        std::fs::write(&input, "paren data").unwrap();
        let cmd = std::path::PathBuf::from(std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into()));
        let text = |s: &str| Arg::Text(s.into());
        let args = vec![text("/c"), text("copy"), text("/Y"), Arg::Path(input.clone().into_os_string()), Arg::Path(output.clone().into_os_string())];
        assert_eq!(launch(cmd.clone(), args, None).unwrap(), None);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
        let copied = loop {
            if let Ok(c) = std::fs::read_to_string(&output)
                && !c.is_empty()
            {
                break c;
            }
            assert!(std::time::Instant::now() < until, "cmd did not copy the file with parentheses in its name");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(copied, "paren data");
        let refused = launch(cmd, vec![text("/c"), text("type"), Arg::Path(dir.join("x & y.txt").into_os_string())], None);
        assert!(refused.is_err(), "an ampersand still reaches cmd's parsing");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while std::fs::remove_dir_all(&dir).is_err() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[test]
    fn batch_shortcut_receives_a_file_path_with_spaces_and_ampersand() {
        let dir = std::env::temp_dir().join(format!("rf-quick-command-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("file & name.txt");
        let output = dir.join("copied.txt");
        let batch = dir.join("receive.bat");
        let shortcut = dir.join("receive.lnk");
        std::fs::write(&input, "test data").unwrap();
        std::fs::write(&batch, b"@copy /Y \"%~1\" \"%~dp0copied.txt\" >nul\r\n").unwrap();
        rf_win::shortcut::create(&shortcut, &batch).unwrap();
        assert_eq!(launch(shortcut, vec![Arg::Path(input.into_os_string())], None).unwrap(), None);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
        let copied = loop {
            if let Ok(contents) = std::fs::read_to_string(&output)
                && !contents.is_empty()
            {
                break contents;
            }
            assert!(std::time::Instant::now() < until, "the batch file did not copy the argument");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(copied, "test data");

        // cmd.exe can still hold the batch file open after writing the output.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
        loop {
            match std::fs::remove_dir_all(&dir) {
                Ok(()) => break,
                Err(err) if err.raw_os_error() == Some(32) && std::time::Instant::now() < until => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(err) => panic!("could not clean up the batch test: {err}"),
            }
        }
    }
}
