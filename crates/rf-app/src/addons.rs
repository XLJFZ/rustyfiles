//! Add-ons: separate programs rustyfiles can install on the user's click and talk to (the first: HyperDownload, the download
//! manager, `gelenmedya/hyperdownload`). An add-on is never code loaded into rustyfiles: it is a program of its own in its own
//! folder, so its licence and its crashes stay apart.
//!
//! WHERE THEY COME FROM. The list is `addons.json` in rustyfiles' own repository: each add-on's version and, for each processor,
//! the URL of its release zip and that zip's SHA-256. A zip whose SHA-256 is not the listed one
//! is not installed. Nothing is downloaded until the user clicks Install or Update.
//!
//! WHERE THEY GO. `<local data>\addons\<id>\<version>\` (local data: `%LOCALAPPDATA%\rustyfiles`, or the portable copy's own
//! `data` folder), with `<local data>\addons\<id>\installed.json` naming the version that is in use. An update unpacks the new
//! version beside the old one and then switches `installed.json`, so a failed update leaves the old one working.
//!
//! `RUSTYFILES_ADDONS_MANIFEST` names another list (a URL, or a file path) for testing.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MANIFEST_URL: &str = "https://raw.githubusercontent.com/gelenmedya/rustyfiles/main/addons.json";

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub addons: Vec<AddonInfo>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AddonInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    /// The source code (shown as a link).
    pub source: String,
    /// One per processor: "x64", "arm64".
    #[serde(default)]
    pub files: std::collections::HashMap<String, FileRef>,
    /// The add-on's browser extension for this version: a zip with the extension's files at its top (HyperDownload). It is loaded
    /// by hand in the browser until it is in the stores; Settings puts the folder ready ([`install_extension`]).
    #[serde(default)]
    pub extension: Option<FileRef>,
    /// New and still settling (inalterm): the Add-ons page puts the "Experimental" pill next to its name.
    #[serde(default)]
    pub experimental: bool,
    /// Who makes it: "rustyfiles" or "community". A list without the field means rustyfiles (the first three add-ons are ours).
    #[serde(default)]
    pub by: Option<String>,
    /// The maker's name, shown beside the "Community" badge.
    #[serde(default)]
    pub author: Option<String>,
    /// The add-on's logo (a PNG, ICO or SVG on the web): the card shows it, read once and kept on disk for when there is no
    /// connection; without it (or before it has come) the card shows a symbol of the app's own.
    #[serde(default)]
    pub icon: Option<String>,
    /// What it is, in one line (English): the store's row shows it for an add-on rustyfiles has no words of its own for.
    #[serde(default)]
    pub summary: Option<String>,
    /// What it does, at length (English): shown when the add-on's row is opened.
    #[serde(default)]
    pub description: Option<String>,
    /// How it is used once installed (English): shown under the description.
    #[serde(default)]
    pub usage: Option<String>,
    /// Optional per-locale card texts keyed by language code (e.g. `"zh-Hans"`, `"de-DE"`, `"tr"`), falling back to the
    /// top-level English fields (issue 6538).
    #[serde(default)]
    pub locales: std::collections::HashMap<String, AddonLocaleText>,
    /// Pictures of it (PNG, JPEG or WebP on the web, `https` only): shown in the opened row, read when it is first opened and kept
    /// on disk for when there is no connection.
    #[serde(default)]
    pub screenshots: Vec<String>,
    /// The argument its program is started with just before Remove (a community add-on: "--uninstall"), so it can undo what it put
    /// outside its folder and end by itself. Notchi's sign-in entry pointed at the removed folder afterwards (Discord, 2026-12-21).
    /// Without it nothing is started: an add-on that does not know the argument would only open.
    #[serde(default)]
    pub uninstall: Option<String>,
}

/// Translated card texts for one locale in `addons.json` (issue 6538).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct AddonLocaleText {
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub usage: Option<String>,
}

/// Who made an add-on or a theme, for the badge on its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    Rustyfiles,
    Community,
}

impl Maker {
    /// The list's `by` field. Anything but "community" (a missing field, a word from a later list) is rustyfiles', so that a list
    /// that does not say is never shown as someone else's work.
    pub fn parse(by: Option<&str>) -> Maker {
        match by {
            Some(b) if b.trim().eq_ignore_ascii_case("community") => Maker::Community,
            _ => Maker::Rustyfiles,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct FileRef {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

/// What `installed.json` says.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Installed {
    pub version: String,
    /// The program to start, relative to the version's folder.
    pub exe: String,
    /// The add-on's name in the list, for its shortcuts. An add-on installed before this was kept has none until its next update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// This machine's processor as the list names it.
pub fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" }
}

impl AddonInfo {
    pub fn maker(&self) -> Maker {
        Maker::parse(self.by.as_deref())
    }

    /// The zip for this machine, if the add-on has one.
    pub fn file(&self) -> Option<&FileRef> {
        self.files.get(arch())
    }

    /// One-line summary for `lang`, falling back to the top-level English summary (issue 6538).
    pub fn summary_for(&self, lang: &str) -> Option<&str> {
        self.locale_entry(lang)
            .and_then(|l| non_empty(l.summary.as_deref()))
            .or_else(|| non_empty(self.summary.as_deref()))
    }

    /// Long description for `lang`, falling back to the top-level English description (issue 6538).
    pub fn description_for(&self, lang: &str) -> Option<&str> {
        self.locale_entry(lang)
            .and_then(|l| non_empty(l.description.as_deref()))
            .or_else(|| non_empty(self.description.as_deref()))
    }

    /// Usage note for `lang`, falling back to the top-level English usage note (issue 6538).
    pub fn usage_for(&self, lang: &str) -> Option<&str> {
        self.locale_entry(lang)
            .and_then(|l| non_empty(l.usage.as_deref()))
            .or_else(|| non_empty(self.usage.as_deref()))
    }

    /// Best matching entry in `locales` for `lang`: exact tag (case-insensitive), then Chinese script (`zh-Hans`/`zh-Hant`),
    /// then primary language subtag (e.g. `fr-FR` -> `fr`, `tr` -> `tr-TR`).
    fn locale_entry(&self, lang: &str) -> Option<&AddonLocaleText> {
        let tag = lang.trim();
        if tag.is_empty() || self.locales.is_empty() {
            return None;
        }
        let pick = |code: &str| self.locales.iter().find(|(k, _)| k.eq_ignore_ascii_case(code)).map(|(_, v)| v);
        if let Some(found) = pick(tag) {
            return Some(found);
        }
        let lower = tag.to_ascii_lowercase();
        let primary = lower.split(['-', '_']).next().unwrap_or("");
        if primary == "zh" {
            let hant = ["-tw", "-hk", "-mo", "-hant", "_tw", "_hk", "_mo", "_hant"].iter().any(|s| lower.contains(s));
            return pick(if hant { "zh-Hant" } else { "zh-Hans" });
        }
        if primary.is_empty() {
            return None;
        }
        if let Some(found) = pick(primary) {
            return Some(found);
        }
        self.locales
            .iter()
            .find(|(k, _)| k.split(['-', '_']).next().is_some_and(|p| p.eq_ignore_ascii_case(primary)))
            .map(|(_, v)| v)
    }

    /// The systems the add-on has a build for, read from the names of its files (`x64` and `arm64` are Windows', the list's first
    /// names; `macos-...` and `linux-...` the others'), in that order, each once. The store shows them on the add-on's row.
    pub fn systems(&self) -> Vec<System> {
        let mut out: Vec<System> = Vec::new();
        for key in self.files.keys() {
            let sys = if key.starts_with("macos") {
                System::MacOs
            } else if key.starts_with("linux") {
                System::Linux
            } else {
                System::Windows
            };
            if !out.contains(&sys) {
                out.push(sys);
            }
        }
        out.sort();
        out
    }
}

/// Non-empty text after trimming whitespace.
fn non_empty(s: Option<&str>) -> Option<&str> {
    s.filter(|t| !t.trim().is_empty())
}

/// A system an add-on runs on (`AddonInfo::systems`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum System {
    Windows,
    MacOs,
    Linux,
}

impl System {
    /// Its name as the store shows it (a name, the same in every language).
    pub fn name(self) -> &'static str {
        match self {
            System::Windows => "Windows",
            System::MacOs => "macOS",
            System::Linux => "Linux",
        }
    }
}

/// Where add-ons are installed: `rustyfiles-addons` BESIDE rustyfiles' own folder (`%LOCALAPPDATA%\rustyfiles-addons`).
///
/// WHY NOT INSIDE IT (2026-12-16): an update of rustyfiles ends every process whose program is under its folder, `%LOCALAPPDATA%\
/// rustyfiles` (Velopack 1.2.161's apply: "Checking for running processes in ..." then "Killing process" for each). With the
/// add-ons in `rustyfiles\addons`, an update also ended inalterm with every shell in it (and would end HyperDownload in the middle
/// of a download, and HyperTask). The updater's log showed inalterm.exe and its two OpenConsole.exe among the killed processes.
///
/// A copy with settings of its own (`RUSTYFILES_CONFIG_DIR`) and the portable copy keep them in their own folder, as before: no
/// updater runs there.
pub fn root() -> Option<PathBuf> {
    let base = crate::settings::local_data_dir()?;
    Some(root_for(&base, keeps_own_folder()))
}

/// The add-ons' folder for a data folder `base`. Pure.
fn root_for(base: &Path, own_folder: bool) -> PathBuf {
    if own_folder {
        return base.join("addons");
    }
    match (base.parent(), base.file_name()) {
        (Some(parent), Some(name)) => parent.join(format!("{}-addons", name.to_string_lossy())),
        _ => base.join("addons"),
    }
}

/// Whether this copy keeps everything in its own data folder (a test copy, the portable copy).
fn keeps_own_folder() -> bool {
    std::env::var_os("RUSTYFILES_CONFIG_DIR").is_some_and(|d| !d.is_empty()) || rf_win::portable::data_dir().is_some()
}

/// Where add-ons were installed up to 1.3.0-beta.1: inside rustyfiles' own folder. What is still there is moved out by
/// [`move_out_of_the_app_folder`]; until then it is used where it is.
fn old_root() -> Option<PathBuf> {
    crate::settings::local_data_dir().map(|d| d.join("addons"))
}

/// The file in an add-on's folder that names its installed version.
const INSTALLED: &str = "installed.json";

/// The name beside the version folders that always leads to the installed one (a junction): a shortcut or a script of the user's
/// own that points in there keeps working after an update (hypertask issue 42).
const CURRENT: &str = "current";

/// Turns [`CURRENT`] in the add-on's folder `dir` to `version`. Nothing goes wrong without it (a disk that knows no junctions).
fn point_current(dir: &Path, version: &str) {
    let (link, target) = (dir.join(CURRENT), dir.join(version));
    if version.eq_ignore_ascii_case(CURRENT) || std::fs::read_link(&link).is_ok_and(|t| t == target) {
        return;
    }
    #[cfg(windows)]
    if let Err(e) = rf_win::junction::point(&link, &target) {
        log::warn!("add-ons: {} does not lead to {version}: {e}", link.display());
    }
}

/// [`CURRENT`] of every installed add-on. Blocking, small reads: off the interface thread. The portable copy has none: a junction
/// holds a full path, and that folder travels.
pub fn sync_current() {
    if keeps_own_folder() {
        return;
    }
    let Some(entries) = root().and_then(|r| std::fs::read_dir(r).ok()) else { return };
    for id in entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()) {
        if let (Some(i), Some(dir)) = (installed(&id), dir_of(&id)) {
            point_current(&dir, &i.version);
        }
    }
}

/// The installed program of `id` by the path that stays the same: through [`CURRENT`].
fn steady_program(id: &str) -> Option<PathBuf> {
    Some(dir_of(id)?.join(CURRENT).join(installed(id)?.exe))
}

/// Whether the add-on `id` is a program of its own that is opened: its card has the Open button, and it has a Start menu entry.
/// Without one it was not found by a search in Start (Windows' or the Dock's) or in HyperSearch, which read the Start menu's
/// shortcuts (2026-12-16). HyperDownload has no window when it is started on its own, its downloads show in rustyfiles; hyperdrive
/// is rclone, which rustyfiles runs.
pub fn opens(id: &str) -> bool {
    id != crate::hyperdownload::ID && id != "hyperdrive"
}

/// The installed add-ons that are opened ([`opens`]), each with the name of its shortcuts. Reads folders.
fn openable() -> Vec<(String, String)> {
    let dirs = [root(), old_root()].into_iter().flatten().filter_map(|r| std::fs::read_dir(r).ok()).flatten().flatten();
    let ids: std::collections::BTreeSet<String> = dirs.map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    ids.into_iter().filter_map(|id| Some((id.clone(), link_name(&id)?))).collect()
}

/// The name of the shortcuts of the installed add-on `id`; `None` when it is not installed or has none.
fn link_name(id: &str) -> Option<String> {
    installed(id).filter(|_| opens(id)).map(|i| link_name_of(id, i.name.as_deref()))
}

/// The add-on's name in the list, when it can be a file name. The id otherwise, and for an add-on installed before
/// `installed.json` had the name. Pure.
fn link_name_of(id: &str, name: Option<&str>) -> String {
    let usable = |n: &&str| !n.is_empty() && !n.ends_with('.') && !n.contains(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c));
    name.map(str::trim).filter(usable).unwrap_or(id).to_string()
}

/// The user's Start menu programs folder.
fn start_menu_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs")).filter(|d| d.is_dir())
}

/// Whether `target` is the program of an add-on of ours, in either add-ons folder.
fn in_our_folders(target: &Path) -> bool {
    [root(), old_root()].into_iter().flatten().any(|r| target.starts_with(r))
}

/// What an entry needs: written when missing (only where `create` says so: the Start menu, not the desktop) or pointing at another
/// version of the add-on, removed when the add-on is gone. A shortcut of that name that points elsewhere (the user's own, a copy
/// built by hand) is never touched. Pure.
fn start_entry_action(existing: Option<&Path>, program: Option<&Path>, create: bool, ours: impl Fn(&Path) -> bool) -> Option<bool> {
    match (existing, program) {
        (Some(e), _) if !ours(e) => None,
        (Some(e), Some(p)) if e == p => None,
        (Some(_), Some(_)) => Some(true),
        (None, Some(_)) => create.then_some(true),
        (Some(_), None) => Some(false),
        (None, None) => None,
    }
}

/// The desktop shortcut called `name`, made only when the user asks for it on the add-ons page.
fn desktop_link(name: &str) -> Option<PathBuf> {
    Some(dirs::desktop_dir()?.join(format!("{name}.lnk")))
}

/// Whether `id` can have a desktop shortcut (an installed add-on that is opened) and has none yet. A file check.
pub fn can_add_desktop_link(id: &str) -> bool {
    !keeps_own_folder() && link_name(id).and_then(|n| desktop_link(&n)).is_some_and(|l| !l.exists())
}

/// Puts a shortcut of `id` on the desktop. Blocking (COM): off the interface thread. Later updates keep it pointing at the
/// installed version ([`sync_start_entries`]), and removing the add-on removes it.
pub fn add_desktop_link(id: &str) -> Result<(), String> {
    let link = link_name(id).and_then(|n| desktop_link(&n)).ok_or("no desktop shortcut for this add-on")?;
    let exe = program(id).ok_or("the add-on is not installed")?;
    rf_win::shortcut::create(&link, &exe).map_err(|e| e.to_string())
}

/// Brings the Start menu entries of the installed add-ons ([`opens`]) in line with their versions, and their desktop
/// shortcuts where the user made one. Blocking (COM, a few small files): off the interface thread. A test copy and the portable
/// copy leave the Start menu and the desktop alone.
pub fn sync_start_entries() {
    // (read without touching what the running copy compares its saves with; a file that cannot be read now: the entries wait)
    if let Some(s) = crate::settings::Settings::load_readonly() {
        sync_start_entries_with(s.addons_in_start);
    }
}

/// [`sync_start_entries`] with the setting's value given (the switch turns it before the file is written): with `in_start` off the
/// Start menu entries we made are taken out. The desktop's shortcuts, made only when asked for, are kept up either way.
pub fn sync_start_entries_with(in_start: bool) {
    for (id, name) in openable() {
        sync_entry(&id, &name, in_start);
    }
}

/// [`sync_start_entries_with`] for one add-on, whose shortcuts are called `name`: one that was just removed has them taken away.
fn sync_entry(id: &str, name: &str, in_start: bool) {
    if keeps_own_folder() {
        return;
    }
    let program = program(id);
    let steady = steady_program(id);
    let places = [start_menu_dir().map(|d| (d.join(format!("{name}.lnk")), true)), desktop_link(name).map(|l| (l, false))];
    for (link, create) in places.into_iter().flatten() {
        let existing = link.is_file().then(|| rf_win::shortcut::resolve(&link).map(|i| i.target).unwrap_or_default());
        // (one that goes through `current` is right after every update: the user's own)
        if existing.is_some() && existing == steady {
            continue;
        }
        let wanted = program.as_deref().filter(|_| in_start || !create);
        match start_entry_action(existing.as_deref(), wanted, create, in_our_folders) {
            Some(true) => {
                if let Some(p) = &program
                    && let Err(e) = rf_win::shortcut::create(&link, p)
                {
                    log::warn!("add-on {id}: {} was not written: {e}", link.display());
                }
            }
            Some(false) => {
                let _ = std::fs::remove_file(&link);
            }
            None => {}
        }
    }
}

/// An update may bring another name: our shortcuts called `from` are called `to` from then on.
fn rename_entries(from: &str, to: &str) {
    if keeps_own_folder() || from == to {
        return;
    }
    for dir in [start_menu_dir(), dirs::desktop_dir()].into_iter().flatten() {
        let (old, new) = (dir.join(format!("{from}.lnk")), dir.join(format!("{to}.lnk")));
        // (names that differ in case only are one file)
        let free = from.eq_ignore_ascii_case(to) || !new.exists();
        if old.is_file() && free && rf_win::shortcut::resolve(&old).is_ok_and(|i| in_our_folders(&i.target)) {
            let _ = std::fs::rename(old, new);
        }
    }
}

/// Takes the add-ons' Start menu entries and desktop shortcuts away: the uninstall deletes the programs they start. One that leads
/// elsewhere is the user's own and stays.
pub fn remove_start_entries() {
    if keeps_own_folder() {
        return;
    }
    for (_, name) in openable() {
        for link in [start_menu_dir().map(|d| d.join(format!("{name}.lnk"))), desktop_link(&name)].into_iter().flatten().filter(|l| l.is_file()) {
            let target = rf_win::shortcut::resolve(&link).map(|i| i.target).unwrap_or_default();
            if start_entry_action(Some(&target), None, false, in_our_folders) == Some(false) {
                let _ = std::fs::remove_file(&link);
            }
        }
    }
}

pub(crate) fn dir_of(id: &str) -> Option<PathBuf> {
    // (an id from the list becomes a folder name: only plain names)
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let new = root()?.join(id);
    // an add-on not moved yet (it was running at every start since the update) stays in use where it is
    if !new.join(INSTALLED).is_file()
        && let Some(old) = old_root().map(|r| r.join(id)).filter(|o| *o != new && o.join(INSTALLED).is_file())
    {
        return Some(old);
    }
    Some(new)
}

/// Moves the add-ons still in rustyfiles' own folder out of it, to [`root`] (see there why). Blocking, a few renames: call it off
/// the interface thread. Gives the ids that were moved.
///
/// An add-on that is running cannot be moved (Windows does not rename a folder whose program is open): it is left where it is,
/// whole, and used there ([`dir_of`]), and the next start tries again. Its `installed.json` goes last, so a move that stops half way
/// leaves the add-on working from its old place. The browser extension's folder is NOT moved: a browser remembers an extension
/// loaded by hand by its folder ([`extension_dir`]).
pub fn move_out_of_the_app_folder() -> Vec<String> {
    let (Some(old), Some(new)) = (old_root(), root()) else { return Vec::new() };
    if old == new || !old.is_dir() {
        return Vec::new();
    }
    let moved = move_addons(&old, &new);
    // (the cached logos come along when nothing is there yet; they are fetched again otherwise)
    if !new.join("logos").exists() {
        let _ = std::fs::rename(old.join("logos"), new.join("logos"));
    }
    if !moved.is_empty() {
        log::info!("add-ons: moved out of rustyfiles' own folder to {}: {}", new.display(), moved.join(", "));
        changed();
    }
    moved
}

/// [`move_out_of_the_app_folder`] between two folders. Pure but for the disk.
fn move_addons(old: &Path, new: &Path) -> Vec<String> {
    let mut moved = Vec::new();
    let Ok(rd) = std::fs::read_dir(old) else { return moved };
    for e in rd.flatten() {
        let from = e.path();
        let id = e.file_name().to_string_lossy().into_owned();
        // (only an installed add-on, and never over one that is already in the new place)
        if !from.join(INSTALLED).is_file() || new.join(&id).join(INSTALLED).is_file() {
            continue;
        }
        let to = new.join(&id);
        if std::fs::create_dir_all(&to).is_err() {
            continue;
        }
        let parts: Vec<_> = std::fs::read_dir(&from)
            .map(|r| r.flatten().map(|p| p.file_name()).filter(|n| n != INSTALLED && n != EXTENSION_DIR).collect())
            .unwrap_or_default();
        let mut done = Vec::new();
        let mut whole = true;
        for name in parts {
            if std::fs::rename(from.join(&name), to.join(&name)).is_ok() {
                done.push(name);
            } else {
                whole = false;
                break;
            }
        }
        if !whole || std::fs::rename(from.join(INSTALLED), to.join(INSTALLED)).is_err() {
            // (put back what went, so the add-on stays whole in its old place until the next try)
            for name in done {
                let _ = std::fs::rename(to.join(&name), from.join(&name));
            }
            let _ = std::fs::remove_dir(&to);
            log::info!("add-ons: {id} is in use, it stays in rustyfiles' own folder until a later start");
            continue;
        }
        // (the folder goes when nothing of it is left; the extension's folder keeps it otherwise)
        let _ = std::fs::remove_dir(&from);
        moved.push(id);
    }
    let _ = std::fs::remove_dir(old);
    moved
}

/// Whether a version from the list may become a folder name: dotted numbers and letters (`1.2.0`, `0.3.0-beta.1`), nothing that
/// climbs out of the add-on's folder. The id was checked from the start (`dir_of`), the version was joined as it came, so a list
/// with `..\..` in it could have made the installer empty or replace another folder (reported privately).
pub(crate) fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        && v.split('.').all(|part| !part.is_empty())
}

// The card and the launcher must agree even if installed.json names another
// program or the helper is empty. Check the staged package the same way.
fn program_file(dir: &Path, id: &str, exe: &str) -> bool {
    if exe.contains(['/', '\\', ':']) {
        return false;
    }
    let path = dir.join(exe);
    if id == "hyperdrive" {
        return exe.eq_ignore_ascii_case("rclone.exe") && path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0);
    }
    path.is_file()
}

/// The version of `id` that is installed, if one is.
pub fn installed(id: &str) -> Option<Installed> {
    let d = dir_of(id)?;
    let i: Installed = serde_json::from_slice(&std::fs::read(d.join(INSTALLED)).ok()?).ok()?;
    (valid_version(&i.version) && program_file(&d.join(&i.version), id, &i.exe)).then_some(i)
}

/// Whether any add-on at all is installed (a folder with its `installed.json` in the add-ons' folder, or in the one they were kept
/// in before): the background check asks the web for the list only then. Reads a folder: call it off the interface thread.
pub fn any_installed() -> bool {
    [root(), old_root()].into_iter().flatten().any(|r| holds_an_addon(&r))
}

fn holds_an_addon(root: &Path) -> bool {
    std::fs::read_dir(root).is_ok_and(|d| d.flatten().any(|e| e.path().join(INSTALLED).is_file()))
}

/// The folder name of an add-on's browser extension, beside its version folders.
const EXTENSION_DIR: &str = "extension";

/// Where the browser extension of `id` is unpacked. ONE place for every version: a browser remembers an extension loaded by hand
/// by its folder, so the folder must not move when the add-on is updated.
pub fn extension_dir(id: &str) -> Option<PathBuf> {
    // (an extension unpacked before the add-ons moved out of rustyfiles' folder stays there, where the browser knows it)
    if let Some(old) = old_root().map(|r| r.join(id).join(EXTENSION_DIR)).filter(|d| d.join("manifest.json").is_file())
        && dir_of(id).is_some()
    {
        return Some(old);
    }
    dir_of(id).map(|d| d.join(EXTENSION_DIR))
}

/// The version of the extension unpacked in `dir` (its manifest's "version"), when there is one.
fn extension_version_in(dir: &Path) -> Option<String> {
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(EXTENSION_DIR).join("manifest.json")).ok()?).ok()?;
    manifest.get("version")?.as_str().map(str::to_string)
}

/// The version of `id`'s extension that is unpacked, when one is.
pub fn extension_version(id: &str) -> Option<String> {
    extension_version_in(extension_dir(id)?.parent()?)
}

// Expand each placeholder from the template once: an error or a path may itself contain braces.
fn extension_restore_error(path: &Path, e: &std::io::Error, restore: &std::io::Error) -> String {
    let template = crate::i18n::tx("install failed ({e}); restoring {path} also failed ({restore})", "install failed ({e}); restoring {path} also failed ({restore})");
    let path = path.display().to_string();
    let e = e.to_string();
    let restore = restore.to_string();
    let mut message = String::new();
    for part in template.split_inclusive('}') {
        if let Some((prefix, name)) = part.rsplit_once('{') {
            let value = match name {
                "e}" => &e,
                "path}" => &path,
                "restore}" => &restore,
                _ => {
                    message.push_str(part);
                    continue;
                }
            };
            message.push_str(prefix);
            message.push_str(value);
        } else {
            message.push_str(part);
        }
    }
    message
}

fn replace_extension(
    staging: &Path,
    target: &Path,
    mut rename: impl FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let backup = target.with_file_name(".extension.old");
    if backup.exists() {
        if target.exists() {
            return Err(crate::i18n::tx("{path} already exists; refusing to replace the current extension", "{path} already exists; refusing to replace the current extension").replace("{path}", &backup.display().to_string()));
        }
        rename(&backup, target).map_err(|e| crate::i18n::tx("could not restore {detail}", "could not restore {detail}").replace("{detail}", &format!("{}: {e}", backup.display())))?;
    }
    let had_target = target.exists();
    if had_target {
        rename(target, &backup).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    if let Err(e) = rename(staging, target) {
        if had_target {
            return match rename(&backup, target) {
                Ok(()) => Err(e.to_string()),
                Err(restore) => Err(extension_restore_error(&backup, &e, &restore)),
            };
        }
        return Err(e.to_string());
    }
    if had_target {
        let _ = std::fs::remove_dir_all(backup);
    }
    Ok(())
}

/// Brings `file` (the extension's zip), checks its SHA-256 and unpacks it into `dir`'s extension folder, in place of what was
/// there. Gives the folder. A zip that is not the listed one, or that has no manifest.json at its top, changes nothing.
fn unpack_extension(dir: &Path, file: &FileRef, cancelled: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let zip = dir.join(".extension.zip");
    let sha = match download(&file.url, &zip, file.size, &|_| {}, cancelled) {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&zip);
            return Err(e);
        }
    };
    if !sha.eq_ignore_ascii_case(file.sha256.trim()) {
        let _ = std::fs::remove_file(&zip);
        return Err(crate::i18n::tx("the download is not the file the list names (its SHA-256 differs): it was not unpacked", "the download is not the file the list names (its SHA-256 differs): it was not unpacked").into());
    }
    let staging = dir.join(".extension.tmp");
    let _ = std::fs::remove_dir_all(&staging);
    let unpacked = rf_archive::extract_with(&zip, &staging, &unpack_limit(), &mut |_| {}, cancelled);
    let _ = std::fs::remove_file(&zip);
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e.to_string());
    }
    if !staging.join("manifest.json").is_file() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(crate::i18n::tx("manifest.json is not at the top of the extension's zip", "manifest.json is not at the top of the extension's zip").into());
    }
    let target = dir.join(EXTENSION_DIR);
    if let Err(e) = replace_extension(&staging, &target, |from, to| std::fs::rename(from, to)) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    Ok(target)
}

/// Puts the browser extension of `info` ready in its folder ([`extension_dir`]): downloaded, checked, unpacked. Blocking.
pub fn install_extension(info: &AddonInfo, cancelled: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let file = info.extension.as_ref().ok_or_else(|| crate::i18n::tx("{name} has no browser extension in the list", "{name} has no browser extension in the list").replace("{name}", &info.name))?;
    let ext = extension_dir(&info.id).ok_or(crate::i18n::tx("no folder for add-ons", "no folder for add-ons"))?;
    let dir = ext.parent().ok_or(crate::i18n::tx("no folder for add-ons", "no folder for add-ons"))?;
    unpack_extension(dir, file, cancelled)
}

/// The installed program of `id`.
pub fn program(id: &str) -> Option<PathBuf> {
    let i = installed(id)?;
    Some(dir_of(id)?.join(&i.version).join(&i.exe))
}

/// Whether `a` is a newer version than `b` (dotted numbers; a part that is not a number counts as 0).
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.trim_start_matches('v').split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect() };
    parts(a) > parts(b)
}

/// How long one request may take to bring its body. It covers the WHOLE body, not a pause in it, which is why a download asks
/// again for the rest when it runs out ([`download`]).
const BODY_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// How long a server may take to begin its answer. There was no such limit, and an update stood at 0 % for good (Discord, 2026-12-30).
const ANSWER_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// How often a running download looks at its cancel switch.
const CANCEL_LOOK: std::time::Duration = std::time::Duration::from_millis(100);

/// The agent for a request to `url`. One that begins with https stays with it: a redirect to plain http is refused.
fn agent_with(body_limit: std::time::Duration, url: &str) -> ureq::Agent {
    let mut config = ureq::Agent::config_builder()
        .https_only(url.starts_with("https://"))
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_recv_response(Some(ANSWER_LIMIT))
        .timeout_recv_body(Some(body_limit))
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build());
    if let Some(proxy) = proxy() {
        config = config.proxy(Some(proxy));
    }
    config.build().into()
}

/// The proxy the user's own traffic goes through, if there is one. ureq reads only the environment on its own (issue 1477: with
/// a global proxy on, the add-on list still ended in "timeout: connect", because that proxy lives in Windows' settings). The
/// environment still comes first (ALL_PROXY, HTTPS_PROXY, HTTP_PROXY; a SOCKS5 URL passes as it is), as ureq would take it, so
/// that Windows' system proxy from the registry never overrides it.
fn proxy() -> Option<ureq::Proxy> {
    if let Some(from_env) = ureq::Proxy::try_from_env() {
        return Some(from_env);
    }
    #[cfg(windows)]
    {
        windows_proxy().and_then(|server| ureq::Proxy::new(&server).ok())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Windows' system proxy as a URL for [`proxy`]: `ProxyEnable` switches it on, `ProxyServer` is either `host:port` for every
/// protocol or a `;`-separated list of `protocol=host:port`. A proxy entry is reached as plain HTTP (or SOCKS5, for `socks=`),
/// whatever protocol it serves.
#[cfg(windows)]
fn windows_proxy() -> Option<String> {
    let key = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings").ok()?;
    if key.get_u32("ProxyEnable").ok()? == 0 {
        return None;
    }
    proxy_url(&key.get_string("ProxyServer").ok()?)
}

/// The proxy address out of a `ProxyServer` value: the first entry that names a usable protocol, or the bare `host:port`
/// that counts for every protocol.
#[cfg(any(windows, test))]
fn proxy_url(server: &str) -> Option<String> {
    for part in server.split(';') {
        let (protocol, address) = match part.trim().split_once('=') {
            Some((p, a)) => (p.trim().to_ascii_lowercase(), a.trim()),
            None => ("http".to_string(), part.trim()),
        };
        let scheme = match protocol.as_str() {
            "http" | "https" => "http",
            "socks" | "socks5" => "socks5",
            _ => continue,
        };
        if !address.is_empty() {
            return Some(format!("{scheme}://{address}"));
        }
    }
    None
}

/// Reads the list (blocking: call it off the UI thread).
pub fn fetch_manifest() -> Result<Manifest, String> {
    let from = std::env::var("RUSTYFILES_ADDONS_MANIFEST").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| MANIFEST_URL.to_string());
    serde_json::from_slice(&read_source(&from)?).map_err(|e| e.to_string())
}

/// The bytes of a list (a URL, or for testing a file path), at most 1 MB. Blocking. Shared with the themes list.
pub(crate) fn read_source(from: &str) -> Result<Vec<u8>, String> {
    read_source_max(from, 1 << 20)
}

/// [`read_source`] with its own size limit. A list longer than the limit is an error that says so: it was cut at the limit before,
/// and the store's theme list (1.17 MB) came out as "EOF while parsing a string".
pub(crate) fn read_source_max(from: &str, max: u64) -> Result<Vec<u8>, String> {
    if from.starts_with("http://") || from.starts_with("https://") {
        let resp = agent_with(BODY_LIMIT, from).get(from).call().map_err(|e| e.to_string())?;
        if resp.status().as_u16() != 200 {
            return Err(format!("HTTP {}", resp.status().as_u16()));
        }
        let mut v = Vec::new();
        resp.into_body().into_reader().take(max + 1).read_to_end(&mut v).map_err(|e| e.to_string())?;
        if v.len() as u64 > max {
            return Err(crate::i18n::tx("the list is larger than {n} MB", "the list is larger than {n} MB").replace("{n}", &(max >> 20).to_string()));
        }
        Ok(v)
    } else {
        std::fs::read(from).map_err(|e| format!("{from}: {e}"))
    }
}

/// How many stars an add-on's repository has and how often its program was downloaded from its releases: the Add-ons page shows the two
/// beside the add-on and sorts by them.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stats {
    pub stars: u64,
    pub downloads: u64,
}

/// The `owner/name` of a GitHub repository's address; `None` for any other address (an add-on kept elsewhere has no numbers).
/// Only the characters GitHub allows in a name pass, because the text goes into an address.
pub(crate) fn github_repo(source: &str) -> Option<String> {
    let rest = source.trim().strip_prefix("https://github.com/")?;
    let mut parts = rest.trim_end_matches('/').split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let name = name.strip_suffix(".git").unwrap_or(name);
    let ok = |s: &str| !s.is_empty() && s.len() <= 100 && s != "." && s != ".." && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}"))
}

/// The stars in GitHub's answer for a repository.
fn stars_in(repo: &serde_json::Value) -> Option<u64> {
    repo.get("stargazers_count")?.as_u64()
}

/// Whether a file of a release is the program itself: an archive, an installer or a package. WHY not every file: a release may also
/// hold the icon, which every rustyfiles that shows the add-on downloads (21,099 times beside 4,767 of the program itself, 2026-12-26),
/// and the checksums and update lists that programs read. Pure.
fn is_package(file: &str) -> bool {
    const KINDS: [&str; 14] =
        [".zip", ".7z", ".tar.gz", ".tar.xz", ".exe", ".msi", ".msix", ".msixbundle", ".nupkg", ".dmg", ".pkg", ".appimage", ".deb", ".rpm"];
    let file = file.to_ascii_lowercase();
    KINDS.iter().any(|k| file.ends_with(k))
}

/// The downloads of the program ([`is_package`]) in every release of one page of GitHub's list of releases.
fn downloads_in(releases: &serde_json::Value) -> Option<u64> {
    let files = releases.as_array()?.iter().flat_map(|r| r.get("assets").and_then(|a| a.as_array()).into_iter().flatten());
    let packages = files.filter(|a| a.get("name").and_then(|n| n.as_str()).is_some_and(is_package));
    Some(packages.filter_map(|a| a.get("download_count")?.as_u64()).sum())
}

/// One answer of GitHub's API, at most 8 MB (a page of a hundred releases with their files is about 1 MB).
/// With it: how many more questions GitHub will answer this hour, when it says so.
fn github_json(path: &str) -> Result<(serde_json::Value, Option<u64>), String> {
    let resp = agent_with(std::time::Duration::from_secs(20), "https://api.github.com/")
        .get(format!("https://api.github.com/{path}"))
        .header("User-Agent", concat!("rustyfiles/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    if resp.status().as_u16() != 200 {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let left = resp.headers().get("x-ratelimit-remaining").and_then(|h| h.to_str().ok()).and_then(|h| h.trim().parse().ok());
    let mut v = Vec::new();
    resp.into_body().into_reader().take(8 << 20).read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok((serde_json::from_slice(&v).map_err(|e| e.to_string())?, left))
}

/// How many of the hour's questions to GitHub are left for the rest of the app: the update check asks the same API.
const QUESTIONS_LEFT_ALONE: u64 = 20;

/// The numbers of the add-ons in `wanted` (id and source), from GitHub, laid over the `kept` ones; and whether anything new came.
/// Blocking: call it off the UI thread.
pub fn fetch_stats(wanted: &[(String, String)], kept: std::collections::HashMap<String, Stats>) -> (std::collections::HashMap<String, Stats>, bool) {
    gather_stats(wanted, kept, github_json)
}

/// [`fetch_stats`] with the way to ask. GitHub answers a computer without an account sixty times an hour. Two questions for each of
/// 35 add-ons were more than that: opening the page once used the hour up, and the update check was refused ("API rate limit
/// exceeded", Discord, 2026-12-30). So the stars of all of them are one question to GitHub's search, which has a limit of its own,
/// the downloads one for each add-on, and it stops while [`QUESTIONS_LEFT_ALONE`] are left. Add-ons with no number yet come first;
/// one that is not reached keeps the number it had.
fn gather_stats(
    wanted: &[(String, String)],
    mut all: std::collections::HashMap<String, Stats>,
    mut ask: impl FnMut(&str) -> Result<(serde_json::Value, Option<u64>), String>,
) -> (std::collections::HashMap<String, Stats>, bool) {
    let mut repos: Vec<(&String, String)> = wanted.iter().filter_map(|(id, source)| Some((id, github_repo(source)?))).collect();
    repos.sort_by_key(|(id, _)| all.contains_key(*id));
    let mut stars = std::collections::HashMap::new();
    for some in repos.chunks(50) {
        let names: Vec<String> = some.iter().map(|(_, repo)| format!("repo:{repo}")).collect();
        let Ok((found, _)) = ask(&format!("search/repositories?per_page=100&q={}", names.join("+"))) else { continue };
        for repo in found.get("items").and_then(|i| i.as_array()).into_iter().flatten() {
            if let (Some(name), Some(n)) = (repo.get("full_name").and_then(|n| n.as_str()), stars_in(repo)) {
                stars.insert(name.to_ascii_lowercase(), n);
            }
        }
    }
    let mut any = false;
    let mut may_ask = true;
    for (id, repo) in repos {
        let had = all.get(id).copied();
        let mut downloads = None;
        if may_ask {
            let mut sum = 0;
            for page in 1..=5 {
                let (list, left) = match ask(&format!("repos/{repo}/releases?per_page=100&page={page}")) {
                    Ok(answer) => answer,
                    Err(e) => {
                        // (a repository that is gone says nothing about the others; a refusal or no connection does)
                        may_ask = e == "HTTP 404";
                        break;
                    }
                };
                may_ask = left.is_none_or(|n| n > QUESTIONS_LEFT_ALONE);
                let Some(n) = downloads_in(&list) else { break };
                sum += n;
                if list.as_array().map_or(0, Vec::len) < 100 {
                    downloads = Some(sum);
                    break;
                }
                if page == 5 || !may_ask {
                    // (only a part was counted: the older number stays when it is the larger one)
                    downloads = Some(sum.max(had.map_or(0, |h| h.downloads)));
                    break;
                }
            }
        }
        let new_stars = stars.get(&repo.to_ascii_lowercase()).copied();
        // (a number is shown only when both are known)
        if let (Some(stars), Some(downloads)) = (new_stars.or(had.map(|h| h.stars)), downloads.or(had.map(|h| h.downloads))) {
            any |= new_stars.is_some() || had != Some(Stats { stars, downloads });
            all.insert(id.clone(), Stats { stars, downloads });
        }
    }
    (all, any)
}

/// The numbers read last, by add-on id, and how old that reading is: kept beside the add-ons, so the page shows them at once and
/// with no connection.
pub fn kept_stats() -> (std::collections::HashMap<String, Stats>, Option<std::time::Duration>) {
    let Some(path) = root().map(|r| r.join(STATS)) else { return Default::default() };
    let kept = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let age = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).map(|t| t.elapsed().unwrap_or_default());
    (kept, age)
}

/// Keeps the numbers for [`kept_stats`].
pub fn keep_stats(stats: &std::collections::HashMap<String, Stats>) {
    let Some(dir) = root() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(STATS), serde_json::to_vec(stats).unwrap_or_default());
}

/// The file of [`kept_stats`] in the add-ons' folder.
const STATS: &str = "stats.json";

/// The most an add-on's archive may unpack to: its catalogue entry names the size of the download only.
fn unpack_limit() -> rf_archive::Options {
    rf_archive::Options { max_bytes: Some(1 << 30), ..Default::default() }
}

/// Where a download is written: the file, the hash of what is in it and how much that is.
struct Sink<'a> {
    out: std::fs::File,
    hash: Sha256,
    done: u64,
    progress: &'a dyn Fn(u64),
}

impl Sink<'_> {
    fn take(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.done + bytes.len() as u64 > DOWNLOAD_MAX {
            return Err(crate::i18n::tx("the file is too large", "the file is too large").into());
        }
        std::io::Write::write_all(&mut self.out, bytes).map_err(|e| e.to_string())?;
        self.hash.update(bytes);
        self.done += bytes.len() as u64;
        (self.progress)(self.done);
        Ok(())
    }

    /// From the file's start again (a server that does not continue a file sends it whole).
    fn restart(&mut self) -> Result<(), String> {
        use std::io::Seek;
        self.out.set_len(0).map_err(|e| e.to_string())?;
        self.out.rewind().map_err(|e| e.to_string())?;
        self.hash = Sha256::new();
        self.done = 0;
        (self.progress)(0);
        Ok(())
    }
}

/// How one request for a file ended: the server sent all it had, or the transfer broke off (with the reason).
enum Got {
    All,
    Cut(String),
}

/// The most an add-on's download may write. (The list's own size of a file is only what the progress shows.)
const DOWNLOAD_MAX: u64 = 2 << 30;

/// Whether a `Content-Range` value ("bytes 100-199/200") starts at the byte `from`.
fn starts_at(range: &str, from: u64) -> bool {
    range.trim().strip_prefix("bytes ").and_then(|r| r.trim_start().split('-').next()?.parse::<u64>().ok()) == Some(from)
}

/// What the thread of a request tells the download ([`fetch`]).
enum Part {
    /// The answer's status, and where the body begins (`Content-Range`).
    Head(u16, Option<String>),
    Bytes(Vec<u8>),
    End,
    Broke(String),
}

/// One request for `url` from the byte the sink stands at. A transfer that breaks off is not an error here: the caller asks again
/// from where it stopped.
///
/// The request runs on a thread of its own, because a wait for the network cannot be broken off: the cancel switch was looked at
/// between two pieces only, so while a server sent nothing the Cancel button did nothing (Discord, 2026-12-30). A cancelled request's
/// thread ends by itself, at its next piece or at the request's time limit.
fn fetch(url: &str, sink: &mut Sink, body_limit: std::time::Duration, cancelled: &dyn Fn() -> bool) -> Result<Got, String> {
    use std::sync::mpsc::RecvTimeoutError;
    let from = sink.done;
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let address = url.to_string();
    std::thread::Builder::new().name("rf-addon-download".into()).spawn(move || request(&address, from, body_limit, &tx)).map_err(|e| e.to_string())?;
    loop {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let part = match rx.recv_timeout(CANCEL_LOOK) {
            Ok(part) => part,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(Got::Cut("the request ended without an answer".into())),
        };
        match part {
            Part::Head(200, _) if from == 0 => {}
            Part::Head(206, range) if range.as_deref().is_some_and(|v| starts_at(v, from)) => {}
            // (another part than the one asked for, or missing Content-Range: all of it again)
            Part::Head(206, _) => {
                sink.restart()?;
                return Ok(Got::Cut("the server sent another part of the file".into()));
            }
            Part::Head(200, _) => sink.restart()?,
            Part::Head(status, _) => return Err(format!("HTTP {status}")),
            Part::Bytes(bytes) => sink.take(&bytes)?,
            Part::End => return Ok(Got::All),
            Part::Broke(why) => return Ok(Got::Cut(why)),
        }
    }
}

/// The request of [`fetch`], told piece by piece to `tx`. Ends when nobody listens any more.
fn request(url: &str, from: u64, body_limit: std::time::Duration, tx: &std::sync::mpsc::SyncSender<Part>) {
    let mut req = agent_with(body_limit, url).get(url);
    if from > 0 {
        req = req.header("Range", format!("bytes={from}-"));
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(Part::Broke(e.to_string()));
            return;
        }
    };
    let range = resp.headers().get("Content-Range").and_then(|v| v.to_str().ok()).map(str::to_string);
    if tx.send(Part::Head(resp.status().as_u16(), range)).is_err() {
        return;
    }
    let mut reader = resp.into_body().into_reader();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let (part, last) = match reader.read(&mut buf) {
            Ok(0) => (Part::End, true),
            Ok(n) => (Part::Bytes(buf[..n].to_vec()), false),
            Err(e) => (Part::Broke(e.to_string()), true),
        };
        if tx.send(part).is_err() || last {
            return;
        }
    }
}

/// The error of an install the user cancelled.
pub(crate) const CANCELLED: &str = "cancelled";

/// How many requests in a row may bring nothing new before a download is given up.
const DRY_TRIES: u32 = 3;

/// The bytes of `url` (a URL, or for testing a file path) into `to`, with the bytes so far told to `progress`; the SHA-256 of what
/// was written. `total` is the size the list names (0: not known).
///
/// A TRANSFER THAT BREAKS OFF IS CONTINUED (issue 1042: "timeout: receive body" at every try, on a connection that brings 50 to
/// 300 KB/s). The time limit of a request covers its whole body, so a 7 MB file never arrived within it, and each try began again
/// from nothing. Now the next request asks for the rest (`Range`), the file and its hash go on from where they stood, and the
/// download is given up only when [`DRY_TRIES`] requests in a row bring nothing. The SHA-256 check afterwards is unchanged, so a
/// file put together wrongly is still refused.
pub(crate) fn download(url: &str, to: &Path, total: u64, progress: &dyn Fn(u64), cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    download_within(BODY_LIMIT, url, to, total, progress, cancelled)
}

/// [`download`] with the time one request may take (the tests use a short one).
fn download_within(body_limit: std::time::Duration, url: &str, to: &Path, total: u64, progress: &dyn Fn(u64), cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    let out = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut sink = Sink { out, hash: Sha256::new(), done: 0, progress };
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        let mut reader = std::fs::File::open(url).map_err(|e| format!("{url}: {e}"))?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if cancelled() {
                return Err(CANCELLED.into());
            }
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            sink.take(&buf[..n])?;
        }
    } else {
        let mut dry = 0u32;
        while total == 0 || sink.done < total {
            let before = sink.done;
            let why = match fetch(url, &mut sink, body_limit, cancelled)? {
                Got::All if total == 0 || sink.done >= total => break,
                Got::All => "the connection closed before the file was complete".to_string(),
                Got::Cut(e) => e,
            };
            if sink.done > before {
                dry = 0;
            } else {
                dry += 1;
                if dry >= DRY_TRIES {
                    return Err(why);
                }
                std::thread::sleep(std::time::Duration::from_millis(400 * u64::from(dry)));
            }
            log::info!("add-on download: broke off at {} of {total} bytes ({why}); asking for the rest", sink.done);
        }
    }
    Ok(sink.hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

// hyperdrive comes in two shapes: gelenmedya/hyperdrive's own release carries rclone's build at the zip's top as rclone.exe, and
// rclone.org's upstream zip keeps it in a versioned folder. addons.json is read live by every released version, and 1.3.4-beta.2
// knows only the upstream shape, so the list keeps pointing at that one until it can say which versions a file needs; this side
// takes both. Every other add-on's program is named after it, at the top.
fn package_layout(staging: &Path, id: &str, version: &str, arch: &str) -> (PathBuf, String) {
    if id == "hyperdrive" {
        if staging.join("rclone.exe").is_file() {
            return (staging.to_owned(), "rclone.exe".into());
        }
        let cpu = if arch == "x64" { "amd64" } else { arch };
        (staging.join(format!("rclone-v{version}-windows-{cpu}")), "rclone.exe".into())
    } else {
        (staging.to_owned(), format!("{id}.exe"))
    }
}

/// Installs (or updates to) `info`'s version for this machine: download, SHA-256 check, unpack beside any older version, switch
/// `installed.json`, remove the older versions. Blocking.
pub fn install(info: &AddonInfo, progress: &dyn Fn(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Installed, String> {
    let file = info.file().ok_or_else(|| crate::i18n::tx("no {arch} build of {name}", "no {arch} build of {name}").replace("{arch}", arch()).replace("{name}", &info.name))?;
    if !valid_version(&info.version) {
        return Err(crate::i18n::tx("the list names a version that is no plain version: {detail}", "the list names a version that is no plain version: {detail}").replace("{detail}", &format!("{:?}", info.version)));
    }
    let dir = dir_of(&info.id).ok_or(crate::i18n::tx("no folder for add-ons", "no folder for add-ons"))?;
    // (each step names its file or folder: a bare "Access is denied (os error 5)" did not say which one refused, issue 7558)
    let at = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    std::fs::create_dir_all(&dir).map_err(|e| at(&dir, e))?;
    let zip = dir.join(".download.zip");
    let total = file.size;
    let got = download(&file.url, &zip, total, &|n| progress(n, total), cancelled);
    let sha = match got {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&zip);
            // (nothing of an add-on that never arrived stays behind: an empty folder looked like a half install, issue 1042.
            // `remove_dir` takes an empty folder only, so an installed version is safe)
            let _ = std::fs::remove_dir(&dir);
            return Err(e);
        }
    };
    if !sha.eq_ignore_ascii_case(file.sha256.trim()) {
        let _ = std::fs::remove_file(&zip);
        return Err(crate::i18n::tx("the download is not the file the list names (its SHA-256 differs): it was not installed", "the download is not the file the list names (its SHA-256 differs): it was not installed").into());
    }
    let staging = dir.join(format!(".{}.tmp", info.version));
    let _ = std::fs::remove_dir_all(&staging);
    let unpacked = rf_archive::extract_with(&zip, &staging, &unpack_limit(), &mut |_| {}, cancelled);
    let _ = std::fs::remove_file(&zip);
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("{}: {e}", staging.display()));
    }
    let (package, exe) = package_layout(&staging, &info.id, &info.version, arch());
    if !program_file(&package, &info.id, &exe) {
        let _ = std::fs::remove_dir_all(&staging);
        if info.id == "hyperdrive" {
            return Err(crate::t!("hyperdrive paketinde rclone.exe eksik veya boş.").into());
        }
        return Err(crate::i18n::tx("{name} is not in the zip", "{name} is not in the zip").replace("{name}", &exe));
    }
    let target = dir.join(&info.version);
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&package, &target).map_err(|e| at(&target, e))?;
    if package != staging {
        let _ = std::fs::remove_dir_all(&staging);
    }
    let old_name = link_name(&info.id);
    let now = Installed { version: info.version.clone(), exe, name: Some(info.name.clone()) };
    let record = dir.join(INSTALLED);
    std::fs::write(&record, serde_json::to_vec_pretty(&now).unwrap_or_default()).map_err(|e| at(&record, e))?;
    if !keeps_own_folder() {
        point_current(&dir, &now.version);
    }
    // the older versions (one still running keeps its files until it ends: what cannot be removed now is left)
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            // (the browser extension's folder is no version: it stays where the browser knows it, and so does `current`)
            if e.path().is_dir() && n != info.version && n != EXTENSION_DIR && n != CURRENT && !n.starts_with('.') {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    // an extension put ready before goes with the program's version (in the same folder, so the browser keeps it)
    if extension_version(&info.id).is_some()
        && info.extension.is_some()
        && let Err(e) = install_extension(info, cancelled)
    {
        log::warn!("add-on {}: its browser extension was not brought up to {}: {e}", info.id, info.version);
    }
    changed();
    if let (Some(from), Some(to)) = (old_name, link_name(&info.id)) {
        rename_entries(&from, &to);
    }
    // (the Start menu entry names the version's folder: it follows the new one)
    sync_start_entries();
    Ok(now)
}

/// Removes `id` (its folder; its own data elsewhere stays).
pub fn remove(id: &str) -> Result<(), String> {
    let dir = dir_of(id).ok_or(crate::i18n::tx("no folder for add-ons", "no folder for add-ons"))?;
    // (with its browser extension, which may still be in rustyfiles' own folder: see [`extension_dir`])
    if let Some(old) = old_root().map(|r| r.join(id)).filter(|o| *o != dir && o.is_dir()) {
        let _ = std::fs::remove_dir_all(old);
    }
    let name = link_name(id);
    let r = std::fs::remove_dir_all(&dir).map_err(|e| e.to_string());
    if let Some(name) = name {
        // (with no settings file yet the shortcuts still go: a removed add-on leaves none behind)
        sync_entry(id, &name, crate::settings::Settings::load_readonly().is_none_or(|s| s.addons_in_start));
    }
    changed();
    r
}

/// An add-on came, went or moved. Called where that was done, off the interface thread: RustyTree's row in the menus is looked at
/// again here, because a menu that opens must not ask the disk.
fn changed() {
    crate::ctx_menu::find_rustytree();
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Bumped when an add-on was installed, updated or removed: what shows an add-on's place (the sidebar's HyperDownload row) looks again.
pub static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// ---------------------------------------------------------------- hypersnip's own settings

/// hypersnip's settings file: `HYPERSNIP_CONFIG_DIR` (its test copies) or `%APPDATA%\hypersnip`, as hypersnip itself reads it.
fn hypersnip_settings_file() -> Option<PathBuf> {
    let dir = match std::env::var_os("HYPERSNIP_CONFIG_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("APPDATA")?).join("hypersnip"),
    };
    Some(dir.join("settings.toml"))
}

/// Whether hypersnip shows its drawing tools after a region is chosen: its setting `instant` turned around (copied as soon as it is
/// drawn when true). A missing file or key is hypersnip's default: the tools. Pure.
pub fn hypersnip_tools_of(text: &str) -> bool {
    !text.parse::<toml::Table>().ok().and_then(|t| t.get("instant").and_then(|v| v.as_bool())).unwrap_or(false)
}

/// `text` (hypersnip's settings file) with the drawing tools on or off; every other key stays as it was. A file that does not read
/// as TOML is not written over. Pure.
pub fn with_hypersnip_tools(text: &str, on: bool) -> Result<String, String> {
    let mut t: toml::Table = if text.trim().is_empty() { toml::Table::new() } else { text.parse().map_err(|e: toml::de::Error| e.to_string())? };
    t.insert("instant".into(), (!on).into());
    Ok(t.to_string())
}

/// Reads hypersnip's setting (blocking: off the interface thread).
pub fn hypersnip_tools() -> bool {
    hypersnip_settings_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| hypersnip_tools_of(&t)).unwrap_or(true)
}

/// Writes hypersnip's setting (blocking). hypersnip reads its file again when a snip starts and when its settings window opens.
pub fn set_hypersnip_tools(on: bool) -> Result<(), String> {
    let file = hypersnip_settings_file().ok_or("no settings folder for hypersnip")?;
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let text = with_hypersnip_tools(&old, on)?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = file.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

#[cfg(test)]
mod hypersnip_tests {
    use super::*;

    #[test]
    fn hypersnip_s_tools_are_its_instant_setting_turned_around() {
        assert!(hypersnip_tools_of(""), "no file: the tools, hypersnip's default");
        assert!(!hypersnip_tools_of("instant = true"));
        assert!(hypersnip_tools_of("instant = false\nformat = \"png\""));
        assert!(hypersnip_tools_of("not toml ["), "a broken file is the default");
    }

    #[test]
    fn writing_the_tools_keeps_the_other_settings() {
        let t = with_hypersnip_tools("format = \"jpeg\"\nquality = 72\ninstant = false\n", false).unwrap();
        assert!(!hypersnip_tools_of(&t));
        let table: toml::Table = t.parse().unwrap();
        assert_eq!(table["format"].as_str(), Some("jpeg"));
        assert_eq!(table["quality"].as_integer(), Some(72));
        assert!(hypersnip_tools_of(&with_hypersnip_tools("", true).unwrap()));
        assert!(with_hypersnip_tools("not toml [", true).is_err(), "a file that does not read is not written over");
    }
}

#[cfg(test)]
mod tests {
    /// The real list and one real release file (GitHub sends that one on to another host). Needs the network.
    #[test]
    #[ignore = "downloads from the network"]
    fn the_real_list_and_a_release_file_arrive() {
        let list = super::fetch_manifest().unwrap();
        let file = list.addons.iter().filter_map(|a| a.file()).filter(|f| f.size > 0).min_by_key(|f| f.size).unwrap();
        let to = std::env::temp_dir().join(format!("rf-addon-live-{}.zip", std::process::id()));
        let sha = super::download(&file.url, &to, file.size, &|_| {}, &|| false).unwrap();
        let _ = std::fs::remove_file(&to);
        assert!(sha.eq_ignore_ascii_case(&file.sha256), "{}", file.url);
    }

    #[test]
    fn a_part_of_a_file_is_taken_only_where_it_was_asked_for() {
        assert!(super::starts_at("bytes 100-199/200", 100));
        assert!(super::starts_at("bytes 0-9/*", 0));
        for bad in ["bytes 0-199/200", "bytes */200", "100-199/200", ""] {
            assert!(!super::starts_at(bad, 100), "{bad}");
        }
    }

    #[test]
    fn the_addons_agent_builds_with_platform_certificates() {
        // Without ureq's platform-verifier feature this panics: Linux opened Add-ons with no response.
        drop(super::agent_with(std::time::Duration::from_secs(1), "https://"));
    }

    #[test]
    fn an_addons_systems_come_from_the_names_of_its_files() {
        let parse = |files: &str| -> super::AddonInfo {
            serde_json::from_str(&format!(r#"{{"id":"a","name":"A","version":"1","license":"MIT","source":"","files":{{{files}}}}}"#)).unwrap()
        };
        let f = r#"{"url":"u","sha256":"s"}"#;
        use super::System::*;
        assert_eq!(parse(&format!(r#""x64":{f},"arm64":{f}"#)).systems(), [Windows]);
        assert_eq!(parse(&format!(r#""macos-x64":{f},"x64":{f},"macos-arm64":{f},"arm64":{f}"#)).systems(), [Windows, MacOs]);
        assert_eq!(parse(&format!(r#""linux-x64":{f},"macos-arm64":{f}"#)).systems(), [MacOs, Linux]);
        assert!(parse("").systems().is_empty());
    }

    #[test]
    fn only_a_github_repository_address_is_asked_for_numbers() {
        assert_eq!(super::github_repo("https://github.com/gelenmedya/hyperdownload").as_deref(), Some("gelenmedya/hyperdownload"));
        assert_eq!(super::github_repo("https://github.com/MertBak/battray/").as_deref(), Some("MertBak/battray"));
        assert_eq!(super::github_repo("https://github.com/a/b.git").as_deref(), Some("a/b"));
        assert_eq!(super::github_repo(""), None, "our first add-ons' tests have no source");
        assert_eq!(super::github_repo("https://gitlab.com/a/b"), None);
        assert_eq!(super::github_repo("https://github.com/a"), None);
        assert_eq!(super::github_repo("https://github.com/a/b/tree/main"), None);
        assert_eq!(super::github_repo("https://github.com/a/b?x=1"), None, "nothing but a name goes into the API's address");
        assert_eq!(super::github_repo("https://github.com/a/.."), None);
    }

    #[test]
    fn stars_and_downloads_are_read_from_githubs_answers() {
        let repo = serde_json::json!({"full_name": "a/b", "stargazers_count": 77});
        assert_eq!(super::stars_in(&repo), Some(77));
        assert_eq!(super::stars_in(&serde_json::json!({"message": "API rate limit exceeded"})), None);
        let releases = serde_json::json!([
            {"tag_name": "v2", "assets": [{"name": "x64.zip", "download_count": 100}, {"name": "arm64.zip", "download_count": 20}]},
            {"tag_name": "v1", "assets": [{"name": "x64.zip", "download_count": 3}]},
            {"tag_name": "v0", "assets": []},
        ]);
        assert_eq!(super::downloads_in(&releases), Some(123), "every package of every release");
        assert_eq!(super::downloads_in(&serde_json::json!([])), Some(0), "no release yet");
        let beside = serde_json::json!([{"tag_name": "v1", "assets": [
            {"name": "notchi-0.2.0-x64.zip", "download_count": 5}, {"name": "BatTray-Setup.EXE", "download_count": 4},
            {"name": "notchi-256.png", "download_count": 1000}, {"name": "SHA256SUMS.txt", "download_count": 1000},
            {"name": "SHA256SUMS.txt.sig", "download_count": 1000}, {"name": "hypertask-0.3.1-x64.zip.sha256", "download_count": 1000},
            {"name": "releases.win-arm64.json", "download_count": 1000}, {"name": "RELEASES", "download_count": 1000}
        ]}]);
        assert_eq!(super::downloads_in(&beside), Some(9), "the program's own files, not its icon, checksums or update lists");
        assert_eq!(super::downloads_in(&serde_json::json!({"message": "Not Found"})), None, "an error is not a count of zero");
    }

    /// Opening the page used up the sixty questions an hour that GitHub answers, and the update check was refused after it.
    #[test]
    fn the_numbers_of_many_addons_leave_questions_for_the_update_check() {
        use super::Stats;
        use std::collections::HashMap;
        let wanted: Vec<(String, String)> = (0..60).map(|i| (format!("a{i}"), format!("https://github.com/Owner/a{i}"))).collect();
        let kept: HashMap<String, Stats> = (0..50).map(|i| (format!("a{i}"), Stats { stars: 1, downloads: 1 })).collect();
        let (mut left, mut searches) = (60u64, 0);
        let ask = |path: &str| {
            if let Some(q) = path.strip_prefix("search/repositories?per_page=100&q=") {
                searches += 1;
                let items: Vec<_> = q.split('+').map(|r| serde_json::json!({"full_name": r.trim_start_matches("repo:"), "stargazers_count": 9})).collect();
                return Ok((serde_json::json!({ "items": items }), Some(9)));
            }
            left -= 1;
            if path.contains("/a55/") {
                return Err("HTTP 404".into());
            }
            Ok((serde_json::json!([{"assets": [{"name": "a.zip", "download_count": 5}]}]), Some(left)))
        };
        let (all, any) = super::gather_stats(&wanted, kept, ask);
        assert!(any);
        assert_eq!((left, searches), (super::QUESTIONS_LEFT_ALONE, 2));
        assert_eq!(all["a59"], Stats { stars: 9, downloads: 5 }, "an add-on with no number yet comes first");
        assert_eq!(all["a0"], Stats { stars: 9, downloads: 5 });
        assert_eq!(all["a49"], Stats { stars: 9, downloads: 1 }, "not reached: new stars, the downloads it had");
        assert!(!all.contains_key("a55"), "a repository without an answer shows no number, and the others go on");
    }

    #[test]
    fn a_refusal_ends_the_questions_and_keeps_the_numbers() {
        use super::Stats;
        let wanted = [("a".to_string(), "https://github.com/o/a".to_string()), ("b".to_string(), "https://github.com/o/b".to_string())];
        let kept = std::collections::HashMap::from([("a".to_string(), Stats { stars: 3, downloads: 4 })]);
        let mut asked = 0;
        let (all, any) = super::gather_stats(&wanted, kept.clone(), |_| {
            asked += 1;
            Err("HTTP 403".into())
        });
        assert_eq!((all, any, asked), (kept, false, 2), "the search and one list");
    }

    #[test]
    fn a_shortcut_has_the_add_ons_name_when_that_can_be_a_file_name() {
        assert_eq!(super::link_name_of("wyspa", Some("Ripple Island")), "Ripple Island");
        assert_eq!(super::link_name_of("wyspa", None), "wyspa", "installed before the name was kept");
        for bad in ["", " ", r"..\..\Startup\x", "a/b", "a:b", "a?", "a."] {
            assert_eq!(super::link_name_of("x", Some(bad)), "x", "{bad:?}");
        }
        let old: super::Installed = serde_json::from_str(r#"{"version":"0.1.0","exe":"wyspa.exe"}"#).unwrap();
        assert_eq!(old.name, None);
    }

    #[test]
    fn no_two_listed_add_ons_share_a_shortcut() {
        let list: super::Manifest = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../addons.json")).unwrap()).unwrap();
        let mut seen = std::collections::HashSet::new();
        for a in list.addons.iter().filter(|a| super::opens(&a.id)) {
            assert_eq!(super::link_name_of(&a.id, Some(&a.name)), a.name, "{}: its name can't be a file name", a.id);
            assert!(seen.insert(a.name.to_lowercase()), "two add-ons would rewrite one shortcut: {}", a.name);
        }
        assert!(!super::opens("hyperdownload") && !super::opens("hyperdrive"));
    }

    /// hypertask issue 42: a shortcut of the user's own through `current` opens the new version after an update, and removing the
    /// add-on's folder does not reach through the link.
    #[cfg(windows)]
    #[test]
    fn current_leads_to_the_installed_version_and_goes_with_the_folder() {
        let root = std::env::temp_dir().join(format!("rf-addons-current-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("hypertask");
        for v in ["2.0.0", "2.1.0"] {
            std::fs::create_dir_all(dir.join(v)).unwrap();
            std::fs::write(dir.join(v).join("hypertask.exe"), v).unwrap();
        }
        let steady = dir.join(super::CURRENT).join("hypertask.exe");
        for v in ["2.0.0", "2.1.0", "2.1.0"] {
            super::point_current(&dir, v);
            assert_eq!(std::fs::read_to_string(&steady).unwrap(), v);
        }
        // (an update removes the older version's folder; the link stays right)
        std::fs::remove_dir_all(dir.join("2.0.0")).unwrap();
        assert_eq!(std::fs::read_to_string(&steady).unwrap(), "2.1.0");
        // a link out of the folder is removed as a link
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("a.txt"), "a").unwrap();
        rf_win::junction::point(&dir.join(super::CURRENT), &outside).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!dir.exists() && outside.join("a.txt").is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_start_entry_follows_the_add_on_and_leaves_other_shortcuts_alone() {
        use std::path::Path;
        let ours = |p: &Path| p.starts_with(r"C:\a\rustyfiles-addons");
        let v1 = Path::new(r"C:\a\rustyfiles-addons\inalterm\0.1.3\inalterm.exe");
        let v2 = Path::new(r"C:\a\rustyfiles-addons\inalterm\0.1.4\inalterm.exe");
        let own = Path::new(r"D:\dev\inalterm\target\release\inalterm.exe");
        assert_eq!(super::start_entry_action(None, Some(v1), true, ours), Some(true), "installed, no entry: written");
        assert_eq!(super::start_entry_action(None, Some(v1), false, ours), None, "no desktop shortcut unless asked for");
        assert_eq!(super::start_entry_action(Some(v1), Some(v1), true, ours), None, "already right");
        assert_eq!(super::start_entry_action(Some(v1), Some(v2), false, ours), Some(true), "an update moves it, the desktop's too");
        assert_eq!(super::start_entry_action(Some(v1), None, false, ours), Some(false), "removed with the add-on");
        assert_eq!(super::start_entry_action(Some(own), Some(v1), true, ours), None, "the user's own shortcut stays");
        assert_eq!(super::start_entry_action(Some(own), None, true, ours), None);
        assert_eq!(super::start_entry_action(None, None, true, ours), None);
    }

    /// The background check for updates asks the web only when an add-on is installed, whichever it is.
    #[test]
    fn any_folder_with_its_installed_file_counts_as_an_installed_add_on() {
        let root = std::env::temp_dir().join(format!("rf-addons-any-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert!(!super::holds_an_addon(&root), "no folder at all");
        std::fs::create_dir_all(root.join("hypertask")).unwrap();
        assert!(!super::holds_an_addon(&root), "a folder without its installed file is no add-on");
        std::fs::write(root.join("hypertask").join(super::INSTALLED), b"{}").unwrap();
        assert!(super::holds_an_addon(&root), "HyperTask alone is enough: not only hyperdownload");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn add_ons_live_beside_the_app_folder_and_a_test_copy_keeps_its_own() {
        use std::path::Path;
        let base = Path::new(r"C:\Users\u\AppData\Local\rustyfiles");
        assert_eq!(super::root_for(base, false), Path::new(r"C:\Users\u\AppData\Local\rustyfiles-addons"));
        assert_eq!(super::root_for(base, true), base.join("addons"));
    }

    #[test]
    fn add_ons_move_out_whole_and_the_extension_stays() {
        let t = std::env::temp_dir().join(format!("rf-addons-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (old, new) = (t.join("rustyfiles").join("addons"), t.join("rustyfiles-addons"));
        let term = old.join("inalterm");
        std::fs::create_dir_all(term.join("0.1.3")).unwrap();
        std::fs::write(term.join("0.1.3").join("inalterm.exe"), b"x").unwrap();
        std::fs::write(term.join("installed.json"), br#"{"version":"0.1.3","exe":"inalterm.exe"}"#).unwrap();
        let hd = old.join("hyperdownload");
        std::fs::create_dir_all(hd.join("1.0.0")).unwrap();
        std::fs::create_dir_all(hd.join("extension")).unwrap();
        std::fs::write(hd.join("extension").join("manifest.json"), b"{}").unwrap();
        std::fs::write(hd.join("installed.json"), b"{}").unwrap();
        // (a folder that is no installed add-on is left alone)
        std::fs::create_dir_all(old.join("half")).unwrap();

        let mut moved = super::move_addons(&old, &new);
        moved.sort();
        assert_eq!(moved, ["hyperdownload", "inalterm"]);
        assert!(new.join("inalterm").join("0.1.3").join("inalterm.exe").is_file());
        assert!(new.join("inalterm").join("installed.json").is_file());
        assert!(!term.exists(), "an emptied folder goes");
        assert!(new.join("hyperdownload").join("1.0.0").is_dir());
        assert!(hd.join("extension").join("manifest.json").is_file(), "the browser knows the extension by its folder");
        assert!(!new.join("hyperdownload").join("extension").exists());
        assert!(old.join("half").is_dir());
        // a second run finds nothing more to move
        assert!(super::move_addons(&old, &new).is_empty());
        let _ = std::fs::remove_dir_all(&t);
    }

    #[cfg(windows)]
    #[test]
    fn an_add_on_in_use_stays_whole_where_it_is() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = std::env::temp_dir().join(format!("rf-addons-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (old, new) = (t.join("rustyfiles").join("addons"), t.join("rustyfiles-addons"));
        let a = old.join("hypertask");
        std::fs::create_dir_all(a.join("2.0.0")).unwrap();
        std::fs::write(a.join("2.0.0").join("hypertask.exe"), b"x").unwrap();
        std::fs::write(a.join("installed.json"), b"{}").unwrap();
        // (held open without delete sharing, as a running program's image is)
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(a.join("2.0.0").join("hypertask.exe")).unwrap();
        assert!(super::move_addons(&old, &new).is_empty());
        assert!(a.join("installed.json").is_file() && a.join("2.0.0").join("hypertask.exe").is_file());
        assert!(!new.join("hypertask").exists());
        drop(held);
        assert_eq!(super::move_addons(&old, &new), ["hypertask"]);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn only_plain_versions_become_folder_names() {
        for ok in ["1.2.0", "0.3.0-beta.1", "2026_12"] {
            assert!(super::valid_version(ok), "{ok}");
        }
        for bad in ["", "..", "../x", r"..\..\x", "1..2", ".hidden", "1.2.", r"C:\x", "a/b", "1.2.0 "] {
            assert!(!super::valid_version(bad), "{bad:?}");
        }
        assert!(!super::valid_version(&"9".repeat(65)), "a name of any length");
    }

    use super::*;

    #[test]
    fn experimental_is_read_and_off_by_default() {
        let m: Manifest = serde_json::from_str(
            r#"{"addons":[{"id":"a","name":"A","version":"1.0.0","license":"MIT","source":"s"},
                          {"id":"b","name":"B","version":"0.1.0","license":"MIT","source":"s","experimental":true}]}"#,
        )
        .unwrap();
        assert!(!m.addons[0].experimental, "an add-on that does not say so is not experimental");
        assert!(m.addons[1].experimental);
    }

    /// The badge: a list that does not say who made an add-on means rustyfiles; "community" is read in any case; the author is kept.
    #[test]
    fn who_made_an_addon_defaults_to_rustyfiles() {
        let m: Manifest = serde_json::from_str(
            r#"{"addons":[{"id":"a","name":"A","version":"1.0.0","license":"MIT","source":"s"},
                          {"id":"b","name":"B","version":"1.0.0","license":"MIT","source":"s","by":"rustyfiles"},
                          {"id":"c","name":"C","version":"1.0.0","license":"MIT","source":"s","by":"Community","author":"chip"},
                          {"id":"d","name":"D","version":"1.0.0","license":"MIT","source":"s","by":"somebody new"}]}"#,
        )
        .unwrap();
        let made: Vec<Maker> = m.addons.iter().map(AddonInfo::maker).collect();
        assert_eq!(made, [Maker::Rustyfiles, Maker::Rustyfiles, Maker::Community, Maker::Rustyfiles]);
        assert_eq!(m.addons[2].author.as_deref(), Some("chip"));
        assert!(m.addons[0].author.is_none());
        // the real list says so for each of ours
        let real: Manifest = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../addons.json")).unwrap()).unwrap();
        // (a community add-on says "community" and names its author)
        assert!(real.addons.iter().all(|a| a.by.as_deref() == Some("rustyfiles") || a.by.as_deref().is_some_and(|b| b.eq_ignore_ascii_case("community") && a.author.is_some())));
    }

    #[test]
    fn hyperdrive_takes_both_its_own_and_the_upstream_zip_layout() {
        let root = std::path::Path::new("staging-that-does-not-exist");
        for (arch, cpu) in [("x64", "amd64"), ("arm64", "arm64")] {
            let (dir, exe) = super::package_layout(root, "hyperdrive", "1.76.1", arch);
            assert_eq!(dir, root.join(format!("rclone-v1.76.1-windows-{cpu}")));
            assert_eq!(exe, "rclone.exe");
        }
        let tmp = std::env::temp_dir().join(format!("rf-hd-layout-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("rclone.exe"), b"MZ").unwrap();
        assert_eq!(super::package_layout(&tmp, "hyperdrive", "0.1.0", "x64"), (tmp.clone(), "rclone.exe".into()));
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(super::package_layout(root, "demo", "1", "x64"), (root.to_owned(), "demo.exe".into()));
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "0.99.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        assert!(newer("v0.2.0", "0.1.9"));
    }

    /// A server on this machine that sends at most `chunk` bytes of `body` per request and then closes the connection, as a
    /// transfer that breaks off; with `continues` it goes on from the `Range` asked for, without it it always starts again.
    /// Returns its address and the count of requests it got.
    fn breaking_server(body: Vec<u8>, chunk: usize, continues: bool) -> (String, std::sync::Arc<std::sync::atomic::AtomicU32>) {
        stalling_server(body, chunk, continues, std::time::Duration::ZERO)
    }

    /// The same, but after its part the server keeps the connection open and silent for `stall` (a slow line: the request's time
    /// runs out with the body unfinished).
    fn stalling_server(body: Vec<u8>, chunk: usize, continues: bool, stall: std::time::Duration) -> (String, std::sync::Arc<std::sync::atomic::AtomicU32>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/addon.zip", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = hits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut asked = 0usize;
                let mut lines = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while lines.read_line(&mut line).is_ok_and(|n| n > 2) {
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        asked = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let from = if continues { asked.min(body.len()) } else { 0 };
                let rest = &body[from..];
                let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                let range = if from > 0 {
                    format!("Content-Range: bytes {from}-{}/{}\r\n", body.len().saturating_sub(1), body.len())
                } else {
                    String::new()
                };
                let _ = write!(stream, "HTTP/1.1 {status}\r\n{range}Content-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
                let _ = stream.write_all(&rest[..rest.len().min(chunk)]);
                let _ = stream.flush();
                if !stall.is_zero() && rest.len() > chunk {
                    std::thread::spawn(move || {
                        std::thread::sleep(stall);
                        drop(stream);
                    });
                }
            }
        });
        (url, hits)
    }

    /// The browser extension's zip is checked, unpacked into ONE folder that stays, and a second one replaces the first in place.
    #[test]
    fn the_extension_is_unpacked_into_a_folder_that_stays() {
        let base = scratch_file("extension");
        let _ = std::fs::remove_dir_all(&base);
        let make = |version: &str| -> FileRef {
            let src = base.join(format!("src-{version}"));
            std::fs::create_dir_all(&src).unwrap();
            std::fs::write(src.join("manifest.json"), format!("{{\"manifest_version\": 3, \"version\": \"{version}\"}}")).unwrap();
            std::fs::write(src.join("background.js"), b"// nothing").unwrap();
            let zip = base.join(format!("ext-{version}.zip"));
            rf_archive::compress(&[src.join("manifest.json"), src.join("background.js")], &zip, rf_archive::Format::Zip, 5, &mut |_| {}, &|| false).unwrap();
            let bytes = std::fs::read(&zip).unwrap();
            FileRef { url: zip.to_string_lossy().into_owned(), sha256: sha_of(&bytes), size: bytes.len() as u64 }
        };
        let dir = base.join("addon");
        let first = unpack_extension(&dir, &make("0.1.0"), &|| false).unwrap();
        assert_eq!(first, dir.join("extension"));
        assert!(first.join("background.js").is_file());
        assert_eq!(extension_version_in(&dir).as_deref(), Some("0.1.0"));
        // the next version lands in the same folder
        let second = unpack_extension(&dir, &make("0.2.0"), &|| false).unwrap();
        assert_eq!(second, first);
        assert_eq!(extension_version_in(&dir).as_deref(), Some("0.2.0"));
        // a zip that is not the listed one changes nothing
        let mut wrong = make("0.3.0");
        wrong.sha256 = "00".repeat(32);
        assert!(unpack_extension(&dir, &wrong, &|| false).is_err());
        assert_eq!(extension_version_in(&dir).as_deref(), Some("0.2.0"));
        assert!(!dir.join(".extension.zip").exists() && !dir.join(".extension.tmp").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_failed_extension_replacement_restores_the_previous_folder() {
        let base = scratch_file("extension-rollback");
        let _ = std::fs::remove_dir_all(&base);
        let target = base.join("extension");
        let staging = base.join(".extension.tmp");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("manifest.json"), b"old version").unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("manifest.json"), b"new version").unwrap();

        let mut renames = 0;
        let result = replace_extension(&staging, &target, |from, to| {
            renames += 1;
            if renames == 2 {
                Err(std::io::Error::other("simulated install rename failure"))
            } else {
                std::fs::rename(from, to)
            }
        });

        assert!(result.is_err());
        assert_eq!(std::fs::read(target.join("manifest.json")).unwrap(), b"old version");
        assert!(!base.join(".extension.old").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn failed_extension_restore_keeps_both_errors_and_the_path() {
        let base = scratch_file("extension-restore-error");
        let _ = std::fs::remove_dir_all(&base);
        let target = base.join("extension");
        let staging = base.join(".extension.tmp");
        let backup = base.join(".extension.old");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        let mut renames = 0;
        let result = replace_extension(&staging, &target, |from, to| {
            renames += 1;
            match renames {
                2 => Err(std::io::Error::other("install error {path}")),
                3 => Err(std::io::Error::other("restore error {e}")),
                _ => std::fs::rename(from, to),
            }
        }).unwrap_err();
        assert!(result.contains("install error {path}"), "{result}");
        assert!(result.contains("restore error {e}"), "{result}");
        assert!(result.contains(&backup.display().to_string()), "{result}");
        assert!(backup.is_dir() && staging.is_dir() && !target.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn extension_replacement_refuses_to_overwrite_an_existing_backup() {
        let base = scratch_file("extension-refuse-existing");
        let _ = std::fs::remove_dir_all(&base);
        let target = base.join("extension");
        let staging = base.join(".extension.tmp");
        let backup = base.join(".extension.old");
        for (folder, content) in [(&target, "current"), (&staging, "new"), (&backup, "previous")] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("manifest.json"), content).unwrap();
        }
        let error = replace_extension(&staging, &target, |_, _| panic!("nothing may be renamed")).unwrap_err();
        assert!(error.contains(&backup.display().to_string()), "{error}");
        for (folder, content) in [(&target, "current"), (&staging, "new"), (&backup, "previous")] {
            assert_eq!(std::fs::read_to_string(folder.join("manifest.json")).unwrap(), content);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_unavailable_build_keeps_the_name_verbatim() {
        let m: Manifest = serde_json::from_str(r#"{"addons":[{"id":"x","name":"Example {arch}","version":"1","license":"MIT","source":"","files":{}}]}"#).unwrap();
        let info = &m.addons[0];
        let err = install(info, &|_, _| {}, &|| false).unwrap_err();
        assert!(err.contains("Example {arch}"), "{err}");
        assert!(err.contains(arch()), "{err}");
        let err = install_extension(info, &|| false).unwrap_err();
        assert!(err.contains("Example {arch}"), "{err}");
    }

    #[test]
    fn a_previous_interrupted_extension_replacement_is_recovered_before_updating() {
        let base = scratch_file("extension-recover");
        let _ = std::fs::remove_dir_all(&base);
        let target = base.join("extension");
        let backup = base.join(".extension.old");
        let staging = base.join(".extension.tmp");
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("manifest.json"), b"old version").unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("manifest.json"), b"new version").unwrap();

        replace_extension(&staging, &target, |from, to| std::fs::rename(from, to)).unwrap();

        assert_eq!(std::fs::read(target.join("manifest.json")).unwrap(), b"new version");
        assert!(!backup.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_list_may_name_an_extension_and_an_older_list_has_none() {
        let with: Manifest = serde_json::from_str(r#"{"addons":[{"id":"x","name":"X","version":"1.0.0","license":"MIT","source":"","files":{},"extension":{"url":"https://example.com/e.zip","sha256":"ab"}}]}"#).unwrap();
        assert_eq!(with.addons[0].extension.as_ref().map(|e| e.url.as_str()), Some("https://example.com/e.zip"));
        let without: Manifest = serde_json::from_str(r#"{"addons":[{"id":"x","name":"X","version":"1.0.0","license":"MIT","source":"","files":{}}]}"#).unwrap();
        assert!(without.addons[0].extension.is_none());
    }

    fn sha_of(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn scratch_file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rf-addon-{}-{name}", std::process::id()))
    }

    /// Issue 1042: a connection that drops after every 300 KB still brings the whole megabyte, in four requests, and it is the
    /// same file.
    #[test]
    fn a_download_that_breaks_off_goes_on_from_where_it_stopped() {
        let body: Vec<u8> = (0..1_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let (url, hits) = breaking_server(body.clone(), 300_000, true);
        let to = scratch_file("resume.zip");
        let told = std::cell::Cell::new(0u64);
        let sha = download(&url, &to, body.len() as u64, &|n| told.set(n), &|| false).unwrap();
        assert_eq!(sha, sha_of(&body));
        assert_eq!(std::fs::read(&to).unwrap(), body);
        assert_eq!(told.get(), body.len() as u64);
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), 4);
        let _ = std::fs::remove_file(&to);
    }

    /// The report itself (issue 1042): the request's time runs out with part of the body there ("timeout: receive body"). The next
    /// request brings the rest.
    #[test]
    fn a_download_whose_request_runs_out_of_time_goes_on_too() {
        let body: Vec<u8> = (0..400_000u32).map(|i| (i.wrapping_mul(40_503) >> 8) as u8).collect();
        let (url, hits) = stalling_server(body.clone(), 150_000, true, std::time::Duration::from_secs(4));
        let to = scratch_file("slow.zip");
        let sha = download_within(std::time::Duration::from_millis(700), &url, &to, body.len() as u64, &|_| {}, &|| false).unwrap();
        assert_eq!(sha, sha_of(&body));
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), 3);
        let _ = std::fs::remove_file(&to);
    }

    /// Discord, 2026-12-30: an update stood at 0 % and its Cancel button did nothing. The server takes the request and never answers.
    #[test]
    fn a_download_that_gets_no_answer_can_be_cancelled() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/addon.zip", listener.local_addr().unwrap());
        // (the connection is kept, unanswered, until the test is over)
        let (over, wait) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let stream = listener.accept();
            let _ = wait.recv();
            drop(stream);
        });
        let to = scratch_file("no-answer.zip");
        let begun = std::time::Instant::now();
        let cancelled = || begun.elapsed() > std::time::Duration::from_millis(300);
        let res = download(&url, &to, 50_000, &|_| {}, &cancelled);
        assert_eq!(res, Err(CANCELLED.to_string()));
        assert!(begun.elapsed() < std::time::Duration::from_secs(5), "it took {:?}", begun.elapsed());
        drop(over);
        server.join().unwrap();
        let _ = std::fs::remove_file(&to);
    }

    /// A server that brings nothing is given up after a few requests, with an error.
    #[test]
    fn a_download_that_brings_nothing_is_given_up() {
        let (url, hits) = breaking_server(vec![7u8; 50_000], 0, true);
        let to = scratch_file("dry.zip");
        assert!(download(&url, &to, 50_000, &|_| {}, &|| false).is_err());
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), DRY_TRIES);
        let _ = std::fs::remove_file(&to);
    }

    /// A server that cannot continue a file starts it again each time: the file never grows past the first part, and that ends
    /// too (no endless asking), with nothing wrong left as if it were whole.
    #[test]
    fn a_server_that_always_starts_again_does_not_keep_the_download_going_for_ever() {
        let (url, hits) = breaking_server(vec![9u8; 100_000], 30_000, false);
        let to = scratch_file("again.zip");
        assert!(download(&url, &to, 100_000, &|_| {}, &|| false).is_err());
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), 1 + DRY_TRIES);
        let _ = std::fs::remove_file(&to);
    }

    #[test]
    fn a_partial_response_without_content_range_is_not_trusted() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/addon.zip", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while lines.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let _ = write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd");
            let _ = stream.flush();
        });
        let to = scratch_file("no-range.zip");
        let out = std::fs::File::create(&to).unwrap();
        let mut sink = Sink { out, hash: Sha256::new(), done: 50, progress: &|_| {} };
        let res = fetch(&url, &mut sink, std::time::Duration::from_secs(5), &|| false);
        let _ = server.join();
        let _ = std::fs::remove_file(&to);
        assert!(matches!(res, Ok(Got::Cut(_))), "expected restart on 206 without Content-Range");
        assert_eq!(sink.done, 0, "sink must restart when Content-Range is missing");
    }

    #[test]
    fn the_registry_proxy_value_turns_into_a_proxy_url() {
        // one proxy for every protocol
        assert_eq!(proxy_url("127.0.0.1:7890").as_deref(), Some("http://127.0.0.1:7890"));
        // per-protocol entries: the proxy itself is still plain HTTP
        assert_eq!(proxy_url("http=10.0.0.2:8080;https=10.0.0.2:8080").as_deref(), Some("http://10.0.0.2:8080"));
        // SOCKS5, as WinINET writes it
        assert_eq!(proxy_url("socks=10.0.0.3:1080").as_deref(), Some("socks5://10.0.0.3:1080"));
        // entries of protocols we cannot speak are skipped
        assert_eq!(proxy_url("ftp=10.0.0.4:21;http=10.0.0.4:8080").as_deref(), Some("http://10.0.0.4:8080"));
        assert!(proxy_url(";=;").is_none());
    }

    #[test]
    fn a_list_is_read_and_the_machines_file_is_picked() {
        let m: Manifest = serde_json::from_str(
            r#"{"addons":[{"id":"hyperdownload","name":"HyperDownload","version":"0.1.0","license":"MIT","source":"https://github.com/gelenmedya/hyperdownload",
               "files":{"x64":{"url":"https://x/a-x64.zip","sha256":"ab","size":10},"arm64":{"url":"https://x/a-arm64.zip","sha256":"cd"}}}]}"#,
        )
        .unwrap();
        let a = &m.addons[0];
        assert_eq!(a.file().map(|f| f.url.ends_with(&format!("-{}.zip", arch()))), Some(true));
        // a list from a later version with fields this one does not know is still read
        let later: Manifest = serde_json::from_str(r#"{"addons":[{"id":"x","name":"X","version":"1","license":"MIT","source":"s","new":1}],"more":true}"#).unwrap();
        assert!(later.addons[0].file().is_none());
        assert_eq!(a.uninstall, None);
        let undo: Manifest = serde_json::from_str(r#"{"addons":[{"id":"x","name":"X","version":"1","license":"MIT","source":"s","uninstall":"--uninstall"}]}"#).unwrap();
        assert_eq!(undo.addons[0].uninstall.as_deref(), Some("--uninstall"));
    }

    #[test]
    fn an_install_checks_the_sha256_and_switches_only_when_it_is_right() {
        let tmp = std::env::temp_dir().join(format!("rf-addons-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        // SAFETY of the env change: this test is the only one that reads RUSTYFILES_CONFIG_DIR in this module's tests
        unsafe { std::env::set_var("RUSTYFILES_CONFIG_DIR", tmp.join("cfg")) };
        // a zip with the program in it
        let src = tmp.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("demo.exe"), b"MZ demo").unwrap();
        let zip = tmp.join("demo.zip");
        rf_archive::compress(&[src.join("demo.exe")], &zip, rf_archive::Format::Zip, 5, &mut |_| {}, &|| false).unwrap();
        let sha: String = Sha256::digest(std::fs::read(&zip).unwrap()).iter().map(|b| format!("{b:02x}")).collect();
        let mut info = AddonInfo { id: "demo".into(), name: "Demo".into(), version: "0.1.0".into(), license: "MIT".into(), source: String::new(), extension: None, files: Default::default(), experimental: false, by: None, author: None, icon: None, summary: None, description: None, usage: None, locales: Default::default(), screenshots: Vec::new(), uninstall: None };
        info.files.insert(arch().into(), FileRef { url: zip.display().to_string(), sha256: "00".into(), size: 0 });
        let err = install(&info, &|_, _| {}, &|| false).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        assert!(installed("demo").is_none(), "nothing installed from a wrong file");
        info.files.get_mut(arch()).unwrap().sha256 = sha.to_uppercase();
        let got = install(&info, &|_, _| {}, &|| false).unwrap();
        assert_eq!(installed("demo"), Some(got));
        assert!(program("demo").unwrap().ends_with("0.1.0/demo.exe") || program("demo").unwrap().ends_with(r"0.1.0\demo.exe"));
        // an update replaces it and the old version's folder goes
        info.version = "0.2.0".into();
        install(&info, &|_, _| {}, &|| false).unwrap();
        assert_eq!(installed("demo").unwrap().version, "0.2.0");
        assert!(!root().unwrap().join("demo").join("0.1.0").exists());
        remove("demo").unwrap();
        assert!(installed("demo").is_none());
        // Share the isolated settings folder so two tests never race to set the environment.
        try_hyperdrive_package(&tmp);
        unsafe { std::env::remove_var("RUSTYFILES_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn try_hyperdrive_package(tmp: &Path) {
        let config = tmp.join("cfg/rclone/rclone.conf");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, b"[work]\ntype = memory\n").unwrap();
        let list: Manifest = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../addons.json")).unwrap()).unwrap();
        let mut info = list.addons.into_iter().find(|i| i.id == "hyperdrive").unwrap();
        let folder = tmp.join("hyperdrive-package");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("rclone.exe"), b"MZ sample").unwrap();
        std::fs::write(folder.join("README.txt"), b"sample").unwrap();
        let zip = tmp.join("hyperdrive.zip");
        let files: Vec<PathBuf> = ["rclone.exe", "README.txt"].iter().map(|n| folder.join(n)).collect();
        rf_archive::compress(&files, &zip, rf_archive::Format::Zip, 5, &mut |_| {}, &|| false).unwrap();
        let bytes = std::fs::read(&zip).unwrap();
        let file = info.files.get_mut(arch()).unwrap();
        file.url = zip.display().to_string();
        file.size = bytes.len() as u64;
        file.sha256 = sha_of(&bytes);
        let first = install(&info, &|_, _| {}, &|| false).unwrap();
        assert_eq!(first.exe, "rclone.exe");
        let exe = root().unwrap().join("hyperdrive").join(&first.version).join("rclone.exe");
        assert_eq!(program("hyperdrive").as_ref(), Some(&exe));
        assert!(exe.with_file_name("README.txt").is_file());
        assert!(!program_file(exe.parent().unwrap(), "hyperdrive", "README.txt"));

        info.version = "99.0.0".into();
        std::fs::write(&zip, b"bad download").unwrap();
        assert!(install(&info, &|_, _| {}, &|| false).unwrap_err().contains("SHA-256"));
        assert_eq!(program("hyperdrive").as_ref(), Some(&exe));
        assert_eq!(installed("hyperdrive"), Some(first));
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ sample");
        std::fs::write(&exe, b"").unwrap();
        assert!(installed("hyperdrive").is_none());
        remove("hyperdrive").unwrap();
        assert!(!exe.exists());
        assert_eq!(std::fs::read(config).unwrap(), b"[work]\ntype = memory\n");
    }

    /// The store's opened row: a list may say what an add-on is, how it is used and show pictures of it; an older list says none.
    #[test]
    fn the_list_can_describe_an_add_on_and_an_older_list_still_reads() {
        let new: Manifest = serde_json::from_str(
            r#"{"addons":[{"id":"x","name":"X","version":"1.0.0","license":"MIT","source":"","summary":"one line","description":"long","usage":"how","screenshots":["https://example.org/a.png","http://example.org/b.png"]}]}"#,
        )
        .unwrap();
        let a = &new.addons[0];
        assert_eq!((a.summary.as_deref(), a.description.as_deref(), a.usage.as_deref()), (Some("one line"), Some("long"), Some("how")));
        assert_eq!(a.screenshots.len(), 2);
        let old: Manifest = serde_json::from_str(r#"{"addons":[{"id":"x","name":"X","version":"1.0.0","license":"MIT","source":""}]}"#).unwrap();
        assert!(old.addons[0].summary.is_none() && old.addons[0].screenshots.is_empty());
    }

    #[test]
    fn localized_addon_texts_match_language_and_fall_back_to_english() {
        let list: Manifest = serde_json::from_str(
            r#"{"addons":[{"id":"x","name":"X","version":"1.0.0","license":"MIT","source":"",
            "summary":"EN summary","description":"EN desc","usage":"EN usage",
            "locales":{
                "zh-Hans":{"summary":"简体简介","description":"简体说明","usage":"  "},
                "fr":{"summary":"Résumé FR"},
                "tr-TR":{"description":"TR açıklama"}
            }}]}"#,
        )
        .unwrap();
        let a = &list.addons[0];
        // exact and script-matched Chinese; blank localized field falls back to English
        assert_eq!(a.summary_for("zh-Hans"), Some("简体简介"));
        assert_eq!(a.description_for("zh-CN"), Some("简体说明"));
        assert_eq!(a.usage_for("zh-Hans"), Some("EN usage"));
        // Traditional Chinese does not accidentally pick Simplified Chinese
        assert_eq!(a.summary_for("zh-Hant"), Some("EN summary"));
        assert_eq!(a.summary_for("zh-TW"), Some("EN summary"));
        // primary language fallback both ways (`fr-FR` -> `fr`, `tr` -> `tr-TR`)
        assert_eq!(a.summary_for("fr-FR"), Some("Résumé FR"));
        assert_eq!(a.description_for("fr-FR"), Some("EN desc"));
        assert_eq!(a.description_for("tr"), Some("TR açıklama"));
        // missing locale falls back to English
        assert_eq!(a.summary_for("de-DE"), Some("EN summary"));
    }
}
