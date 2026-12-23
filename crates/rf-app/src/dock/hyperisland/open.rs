//! A notice can name an item to select or an address for its own installed program.
//! Check each button off the Dock's thread after acceptance and again on the click.

use std::path::{Path, PathBuf};
use std::process::Command;

use rf_win::dock::hyperisland::notice::{Action, Notice, Target, Verb};

fn file_or_folder(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() || m.is_dir())
}

fn executable(path: &Path) -> bool {
    path.is_absolute() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

pub(super) fn available(app: &str, action: &Action) -> bool {
    action.target(app, file_or_folder, |id| crate::addons::program(id).is_some_and(|p| executable(&p))).is_some()
}

pub(super) fn follow(notice: Notice, action: Option<Action>) {
    let mut program = None;
    let installed = |id: &str| {
        program = crate::addons::program(id);
        program.is_some()
    };
    let target = match &action {
        Some(a) => a.target(&notice.app, file_or_folder, installed),
        None => notice.target(file_or_folder, installed),
    };
    match target {
        Some(Target::Select(path)) => select(path),
        Some(Target::Address(verb, address)) => {
            if let Some(mut cmd) = program.and_then(|exe| address_command(exe, verb, address)) {
                let _ = cmd.spawn();
            }
        }
        None => {}
    }
}

fn address_command(exe: PathBuf, verb: Verb, address: &str) -> Option<Command> {
    // Even a damaged installation record must never send an address through a batch interpreter.
    if !executable(&exe) {
        return None;
    }
    let mut cmd = Command::new(exe);
    cmd.arg(match verb { Verb::Open => "--open", Verb::Copy => "--copy" }).arg(address);
    Some(cmd)
}

fn select(path: &Path) {
    let mut path = rf_core::history::clean_path(path);
    let Some((parent, name)) = crate::workspace::selection_for(&path) else { return };
    if let rf_core::Location::Path(dir) = parent {
        // The list selects by exact name. Ask for the spelling on disk without resolving a link to its target.
        let Ok(Some(entry)) = rf_win::stat_entry(&dir, &name) else { return };
        path = dir.join(&*entry.name);
    }
    let message = format!("{}{}", crate::workspace::SELECT_PREFIX, path.display());
    if std::env::var_os("RUSTYFILES_MULTI_INSTANCE").is_none()
        && rf_win::single_instance::send_to(&rf_win::single_instance::instance_name(), &message)
    {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = selection_command(&exe, &path).spawn();
    }
}

// The Dock lives in a separate process. On a cold start pass the path privately to
// the selection branch, never as a command-line argument that could reach Explorer.
pub(crate) const SELECT_ARG: &str = "--island-select";
pub(crate) const SELECT_ENV: &str = "RUSTYFILES_ISLAND_SELECT";

fn selection_command(exe: &Path, path: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.arg(SELECT_ARG).env(SELECT_ENV, path);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn the_address_is_a_single_argument_even_with_quotes_and_switches() {
        let exe = Path::new(r"C:\add ons\hypersnip.exe");
        let address = r#"hypersnip:show "a b" --other & more"#;
        for (verb, flag) in [(Verb::Copy, "--copy"), (Verb::Open, "--open")] {
            let cmd = address_command(exe.into(), verb, address).unwrap();
            assert_eq!(cmd.get_program(), exe.as_os_str());
            assert!(cmd.get_args().eq([OsStr::new(flag), OsStr::new(address)]));
        }
        for bad in [r"C:\test.cmd", r"C:\test.bat", "hypersnip.exe"] {
            assert!(address_command(bad.into(), Verb::Copy, address).is_none());
        }
    }

    #[test]
    fn a_cold_start_keeps_the_item_off_the_command_line() {
        let exe = Path::new(r"C:\app\rustyfiles.exe");
        let file = Path::new(r"C:\clips\A & B, test.exe");
        let cmd = selection_command(exe, file);
        assert_eq!(cmd.get_program(), exe.as_os_str());
        assert!(cmd.get_args().eq([OsStr::new(SELECT_ARG)]));
        assert!(cmd.get_envs().eq([(OsStr::new(SELECT_ENV), Some(file.as_os_str()))]));
    }
}
