//! Which file names may stand on another program's command line. A shell reads more than its arguments: a file called `$(calc).txt`
//! dropped on PowerShell, or `a&calc.txt` on cmd, is a command to it, and the name is whatever the file's sender chose (private security
//! reports). Asked by everything that hands files to a program: the file list, the Dock's icons and the desktop.

use std::path::Path;

/// The characters cmd still acts on inside double quotes, or that end them.
const CMD_READS: [char; 10] = ['&', '|', '<', '>', '^', '%', '!', '"', '\r', '\n'];

fn is_program(exe: &Path, names: &[&str]) -> bool {
    exe.file_stem().is_some_and(|s| names.iter().any(|n| s.eq_ignore_ascii_case(n)))
}

/// Windows Terminal starts another command at every `;`, in quotes too.
pub fn splits_terminal(exe: &Path, path: &str) -> bool {
    path.contains(';') && is_program(exe, &["wt", "windowsterminal"])
}

/// Whether `files` can go after `args` on `exe`'s command line and be read as file names only. PowerShell without `-File` takes a
/// plain argument as a command, and still gets a path that is nothing but a path to it (a script let go on its icon runs, as before).
pub fn takes_as_names<'a>(exe: &Path, args: &[String], files: impl IntoIterator<Item = &'a str>) -> bool {
    let files: Vec<&str> = files.into_iter().collect();
    if is_program(exe, &["cmd"]) {
        return !files.iter().any(|f| f.contains(CMD_READS));
    }
    if is_program(exe, &["powershell", "pwsh"]) {
        let all: Vec<String> = args.iter().cloned().chain(files.iter().map(|f| f.to_string())).collect();
        let plain = |f: &&str| f.chars().all(|c| c.is_alphanumeric() || matches!(c, '\\' | ':' | '.' | '_' | '-'));
        return powershell_runs_a_file(&all) || files.iter().all(plain);
    }
    !files.iter().any(|f| splits_terminal(exe, f))
}

/// Whether PowerShell, given `args`, runs a script FILE with what follows as its arguments, so that a file name among them is never
/// read as PowerShell (`$(calc).txt`). An allowlist (a private security report showed a list of refused switches missed `/c`, `–c` with
/// another dash, `-cwa`, `-commandw` and plain arguments, which Windows PowerShell takes as a command): the `-File` switch must come,
/// and before it only switches that are not a command and the values of the few that take one.
pub fn powershell_runs_a_file(args: &[String]) -> bool {
    // a switch's name: after `-`, `/` or another dash (PowerShell takes the en and em dashes and the horizontal bar too)
    let switch = |a: &str| -> Option<String> {
        let t = a.trim_start_matches(['-', '/', '\u{2013}', '\u{2014}', '\u{2015}']);
        (t.len() < a.len() && !t.is_empty()).then(|| t.to_ascii_lowercase())
    };
    let is = |name: &str, full: &str, shortest: usize| name.len() >= shortest && full.starts_with(name);
    // switches that take a value (the next argument)
    let takes_value = |n: &str| {
        is(n, "executionpolicy", 2) || n == "ep" || is(n, "windowstyle", 1) || is(n, "workingdirectory", 2) || n == "wd" || is(n, "configurationname", 4)
            || is(n, "inputformat", 2) || is(n, "outputformat", 2) || is(n, "settingsfile", 2) || is(n, "version", 1)
    };
    let mut value_next = false;
    for a in args {
        if value_next {
            value_next = false;
            continue;
        }
        let Some(n) = switch(a) else { return false };
        // -File: what follows is the script and its arguments
        if is(&n, "file", 1) {
            return true;
        }
        if takes_value(&n) {
            value_next = true;
            continue;
        }
        // anything that is or may be a command
        if n.starts_with('c') || n.starts_with('e') || n == "cwa" {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{Path, splits_terminal, takes_as_names};

    fn takes(exe: &str, args: &[&str], file: &str) -> bool {
        takes_as_names(Path::new(exe), &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), [file])
    }

    #[test]
    fn a_name_that_is_a_command_never_reaches_a_shell() {
        for ps in ["C:/W/powershell.exe", "C:/P/pwsh.exe", "PowerShell.EXE"] {
            for name in ["C:/x/$(calc).txt", "C:\\x\\a;calc.txt", "C:\\x\\a b.txt", "C:\\x\\it's.txt", "C:\\x\\a`b.txt", "C:\\x\\a\u{2019}b.txt", "C:\\x\\a&b.txt"] {
                assert!(!takes(ps, &[], name), "{ps} {name}");
                assert!(!takes(ps, &["-Command", "Get-Item"], name), "{ps} {name}");
                assert!(takes(ps, &["-File", "s.ps1"], name), "after a script it is that script's argument: {name}");
            }
            assert!(takes(ps, &[], "C:\\x\\\u{131}\u{15f}_1.ps1"), "a script on PowerShell's icon still runs");
        }
        for name in ["C:\\a&calc.txt", "C:\\100%.txt", "C:\\a^b.txt", "C:\\a!b.txt"] {
            assert!(!takes("C:/W/System32/cmd.exe", &["/k"], name), "{name}");
        }
        assert!(takes("cmd.exe", &["/k"], "C:\\a (1) b.txt"));
        assert!(splits_terminal(Path::new("wt.exe"), "C:\\a;calc.txt") && !takes("WindowsTerminal.exe", &[], "C:\\a;calc.txt"));
    }

    #[test]
    fn other_programs_get_any_name() {
        for name in ["C:\\$(calc).txt", "C:\\a&b;c 100%.txt"] {
            assert!(takes("C:/Program Files/VLC/vlc.exe", &["--one-instance"], name), "{name}");
        }
    }

    #[test]
    fn powershell_takes_paths_only_after_file() {
        let ok = |v: &[&str]| super::powershell_runs_a_file(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(ok(&["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "C:/s.ps1", "$(calc).txt"]));
        assert!(ok(&["-f", "C:/s.ps1", "x"]));
        assert!(ok(&["/File", "C:/s.ps1"]));
        assert!(!ok(&["C:/x/$(calc).txt"]), "a plain argument is a command to Windows PowerShell");
        assert!(!ok(&["-Command", "Get-Item", "x"]));
        assert!(!ok(&["/c", "x"]));
        assert!(!ok(&["\u{2013}c", "x"]), "another dash");
        assert!(!ok(&["-cwa", "x"]));
        assert!(!ok(&["-commandw", "x"]));
        assert!(!ok(&["-EncodedCommand", "AAA"]));
        assert!(!ok(&["-NoProfile"]), "no -File at all");
    }
}
