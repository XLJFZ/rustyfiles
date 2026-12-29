//! The Start panel's own pinned apps: a small JSON file in the config folder (`start-pins.json`), seeded once from the apps pinned to
//! the Windows taskbar and after that the user's own list (right click an app in the panel: pin / unpin). Windows' own stores are
//! never touched. Pure apart from [`load`] and [`save`], which only take a path.
//!
//! An entry is the app's id in `shell:AppsFolder` (exactly what [`crate::apps::App::id`] holds), so a pin survives a rename or a
//! re-install; the name is only a cache for showing something when the app is gone. An entry whose app is not installed is kept in
//! the file (a package can come back) and not shown.
//!
//! A shortcut pinned by its file (issue 4730) is an entry like any other: its id is the path of our own copy of the .lnk, in the
//! folder [`LINKS`] beside the file. Windows opens the copy, so its arguments, start folder and "Run as administrator" stay as they
//! are, and it works after the original is gone.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::model::PinnedApp;
use crate::apps::App;

/// The file's name in the config folder.
pub const FILE: &str = "start-pins.json";

/// The folder in the config folder that holds our copies of the pinned shortcuts.
pub const LINKS: &str = "start-pins";

/// How many apps the first seeding takes from the taskbar.
pub const SEED_MAX: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub id: String,
    /// The app's name when it was pinned.
    pub name: String,
    /// The folder the pin is in (issue 88: "group icons on start menu ... the same behavior of windows"): pins with the same folder
    /// name are one tile, where the first of them stands. A program from before folders reads the file and shows them one by one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinFile {
    pub version: u32,
    /// The taskbar's pins have been copied in (once: an empty list after that is the user's choice).
    pub seeded: bool,
    pub pins: Vec<Pin>,
}

impl Default for PinFile {
    fn default() -> Self {
        PinFile { version: 1, seeded: false, pins: Vec::new() }
    }
}

/// Two ids name the same app (the AppUserModelIDs of packaged apps differ only in case between sources).
pub fn same_id(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Whether "Pin to Start" is offered for a file, by its name alone: the menus ask this while they are built, so nothing is read.
pub fn takes(path: &Path, is_dir: bool) -> bool {
    !is_dir && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// The copy a pin's id names, if it is one of ours. Not any .lnk: "All apps" has Start menu shortcuts under their own path too, and a
/// pin of one that is gone stays hidden.
pub fn own_link(id: &str) -> Option<PathBuf> {
    let p = Path::new(id);
    (p.is_absolute() && takes(p, false) && p.parent()?.file_name()?.eq_ignore_ascii_case(LINKS)).then(|| p.to_path_buf())
}

/// Deletes the copy `id` names, and nothing but a shortcut directly in `dir`, our own folder: an id is text from a file, and may name
/// somebody's original. A copy that is gone already is no error.
fn remove_link(id: &str, dir: &Path) -> std::io::Result<()> {
    match own_link(id).filter(|l| l.parent() == Some(dir)).map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn link_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The file names of every pin in the pin files in `dir`: the list itself and any backup beside it, whose pins must work when it is
/// put back. `None` when one of them cannot be read to the last pin.
fn named_links(dir: &Path) -> Option<std::collections::HashSet<String>> {
    let mut named = std::collections::HashSet::new();
    for e in std::fs::read_dir(dir).ok()? {
        let path = e.ok()?.path();
        let name = link_name(&path);
        if !name.starts_with(LINKS) || name == LINKS || name.ends_with(".tmp") {
            continue;
        }
        let list: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
        for pin in list.get("pins")?.as_array()? {
            named.insert(link_name(Path::new(pin.get("id")?.as_str()?)));
        }
    }
    Some(named)
}

/// Deletes the copies no pin file beside `file` names: what an unpin could not delete, or a crash left. When in doubt it keeps them.
/// One made less than `older_than` ago stays, its pin may not be written yet (by the time it was created: a copy has the "modified"
/// time of its original).
pub fn sweep_links(file: &Path, older_than: Duration) {
    let dir = file.with_file_name(LINKS);
    let Ok(copies) = std::fs::read_dir(&dir) else { return };
    let Some(named) = file.parent().and_then(named_links) else { return };
    for e in copies.flatten() {
        let old = e.metadata().and_then(|m| m.created()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= older_than));
        if old && !named.contains(&link_name(&e.path())) {
            let _ = remove_link(&e.path().to_string_lossy(), &dir);
        }
    }
}

impl PinFile {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// `None` for text that is not a pin file. An entry this version cannot read costs only itself.
    pub fn parse(text: &str) -> Option<PinFile> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let obj = v.as_object()?;
        let pins = obj
            .get("pins")
            .and_then(|p| p.as_array())
            .map(|a| a.iter().filter_map(|e| serde_json::from_value::<Pin>(e.clone()).ok()).filter(|p| !p.id.trim().is_empty()).collect())
            .unwrap_or_default();
        Some(PinFile {
            version: obj.get("version").and_then(|x| x.as_u64()).unwrap_or(1) as u32,
            seeded: obj.get("seeded").and_then(|x| x.as_bool()).unwrap_or(false),
            pins: dedupe(pins),
        })
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pins.iter().any(|p| same_id(&p.id, id))
    }

    /// Pins an app at the end of the list. False when it already is, and for a copy of ours: it went with its pin.
    pub fn pin(&mut self, app: &App) -> bool {
        if self.is_pinned(&app.id) || own_link(&app.id).is_some() {
            return false;
        }
        self.pins.push(Pin { id: app.id.clone(), name: app.name.clone(), folder: None });
        true
    }

    /// Pins a shortcut file at the end of the list by a copy of it in `dir`, and returns the new pin. `None`: that very shortcut (the
    /// same name and content) is pinned already. The program is never compared: two shortcuts that start one with other arguments are
    /// two pins. Reads and writes the disk: a worker thread.
    pub fn add_path(&mut self, path: &Path, dir: &Path) -> std::io::Result<Option<Pin>> {
        if !takes(path, false) {
            return Err(std::io::Error::other("not a shortcut"));
        }
        let bytes = std::fs::read(path)?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if self.pins.iter().any(|p| p.name == name && own_link(&p.id).is_some_and(|l| std::fs::read(l).is_ok_and(|b| b == bytes))) {
            return Ok(None);
        }
        let copy = super::startdrag::copy_link_unique(path, dir).ok_or_else(|| std::io::Error::other("the shortcut could not be copied"))?;
        let pin = Pin { id: copy.to_string_lossy().into_owned(), name, folder: None };
        // (a pin whose copy had gone missing has it back)
        if self.is_pinned(&pin.id) {
            return Ok(None);
        }
        self.pins.push(pin.clone());
        Ok(Some(pin))
    }

    /// Removes a pin. False when there was none.
    pub fn unpin(&mut self, id: &str) -> bool {
        let before = self.pins.len();
        self.pins.retain(|p| !same_id(&p.id, id));
        self.pins.len() != before
    }

    /// What the grid shows, in the file's order: the app of each pin that is installed, and each of our own shortcuts. The disk is not
    /// asked: a pin whose copy is missing is shown, so that it can be unpinned.
    pub fn shown_apps(&self, apps: &[App]) -> Vec<App> {
        let own = |p: &Pin| own_link(&p.id).map(|_| App { name: p.name.clone(), id: p.id.clone() });
        self.pins.iter().filter_map(|p| apps.iter().find(|a| same_id(&a.id, &p.id)).cloned().or_else(|| own(p))).collect()
    }

    /// The pins whose app is installed, in the file's order: `(index in `apps`, pin)`.
    pub fn resolve<'a>(&'a self, apps: &[App]) -> Vec<(usize, &'a Pin)> {
        self.pins.iter().filter_map(|p| apps.iter().position(|a| same_id(&a.id, &p.id)).map(|i| (i, p))).collect()
    }
}

fn dedupe(pins: Vec<Pin>) -> Vec<Pin> {
    let mut out: Vec<Pin> = Vec::with_capacity(pins.len());
    for p in pins {
        if !out.iter().any(|o| same_id(&o.id, &p.id)) {
            out.push(p);
        }
    }
    out
}

/// The apps among `apps` that the Windows taskbar has pinned, in the taskbar's order. A pin is matched to an app by its
/// AppUserModelID, else by its program (the last two parts of the program's path end the app's id), else by its name.
pub fn seed(taskbar: &[PinnedApp], apps: &[App]) -> Vec<Pin> {
    let mut out: Vec<Pin> = Vec::new();
    for t in taskbar {
        let found = find_app(t, apps);
        if let Some(a) = found
            && !out.iter().any(|o| same_id(&o.id, &a.id))
        {
            out.push(Pin { id: a.id.clone(), name: a.name.clone(), folder: None });
        }
        if out.len() >= SEED_MAX {
            break;
        }
    }
    out
}

fn find_app<'a>(t: &PinnedApp, apps: &'a [App]) -> Option<&'a App> {
    if let Some(aumid) = t.aumid.as_deref().filter(|a| !a.is_empty())
        && let Some(a) = apps.iter().find(|a| same_id(&a.id, aumid))
    {
        return Some(a);
    }
    if let Some(exe) = t.exe.as_deref() {
        let tail = last_two_parts(exe);
        if !tail.is_empty()
            && let Some(a) = apps.iter().find(|a| a.id.to_lowercase().replace('/', "\\").ends_with(&tail))
        {
            return Some(a);
        }
    }
    let name = fold(&t.name);
    if name.is_empty() {
        return None;
    }
    apps.iter().find(|a| fold(&a.name) == name)
}

/// `\folder\program.exe` of a path, lower case ("" for a bare file name: too weak to match by).
fn last_two_parts(path: &str) -> String {
    let p = path.to_lowercase().replace('/', "\\");
    let parts: Vec<&str> = p.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return String::new();
    }
    format!("\\{}\\{}", parts[parts.len() - 2], parts[parts.len() - 1])
}

fn fold(s: &str) -> String {
    s.trim().chars().flat_map(char::to_lowercase).filter(|c| *c != '\u{307}').collect()
}

/// Reads the file. `None`: there is none, or it is not readable as one (see [`load_checked`] to tell the two apart).
pub fn load(path: &Path) -> Option<PinFile> {
    match load_checked(path) {
        Loaded::Found(f) => Some(f),
        _ => None,
    }
}

/// What the pin file turned out to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    /// There is no file: a first run.
    Absent,
    /// There is one and it could not be read (locked for a moment, half written, damaged): it may hold the user's own pins, so it is
    /// never written over without being set aside first.
    Unreadable,
    Found(PinFile),
}

pub fn load_checked(path: &Path) -> Loaded {
    match std::fs::read_to_string(path) {
        Ok(text) => PinFile::parse(&text).map_or(Loaded::Unreadable, Loaded::Found),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Loaded::Absent,
        Err(_) => Loaded::Unreadable,
    }
}

/// What to do with a loaded file at the start of the Start panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// The user's own list: use it as it is.
    Use(PinFile),
    /// Not seeded yet: copy the taskbar's pins in, starting from this file. `set_aside`: the file on disk could not be read and must
    /// be moved out of the way first (and the seeding does not happen if that fails).
    Seed { base: PinFile, set_aside: bool },
    /// Cannot decide now (the app list is not known yet): ask again at the next opening.
    Wait,
}

pub fn plan(loaded: Loaded, apps_known: bool) -> Plan {
    match loaded {
        Loaded::Found(f) if f.seeded => Plan::Use(f),
        _ if !apps_known => Plan::Wait,
        Loaded::Found(base) => Plan::Seed { base, set_aside: false },
        Loaded::Absent => Plan::Seed { base: PinFile::default(), set_aside: false },
        Loaded::Unreadable => Plan::Seed { base: PinFile::default(), set_aside: true },
    }
}

/// The file after seeding. `taskbar` is `None` when the taskbar's pins could not be read (the shell thread did not answer): then
/// there is no seeding and the file is NOT marked as seeded, so the next opening tries again; an empty list that came from a failed
/// read must not become the user's choice for good.
pub fn seeded_file(mut base: PinFile, taskbar: Option<&[PinnedApp]>, apps: &[App]) -> Option<PinFile> {
    let taskbar = taskbar?;
    if base.pins.is_empty() {
        base.pins = seed(taskbar, apps);
    }
    base.seeded = true;
    Some(base)
}

/// Moves an unreadable pin file out of the way (`start-pins.json.broken`, then `.broken2` ... never over an earlier one).
pub fn set_aside(path: &Path) -> std::io::Result<std::path::PathBuf> {
    for n in 1..100 {
        let name = if n == 1 { "broken".to_string() } else { format!("broken{n}") };
        let to = path.with_extension(format!("json.{name}"));
        if !to.exists() {
            std::fs::rename(path, &to)?;
            return Ok(to);
        }
    }
    Err(std::io::Error::other("too many set-aside pin files"))
}

/// Writes snapshots of the pin list in the order they were taken, whatever order the writing threads run in: a snapshot older than
/// one already written is dropped (two quick pin / unpin clicks must leave the later list on disk).
pub struct OrderedWriter {
    next: std::sync::atomic::AtomicU64,
    done: std::sync::Mutex<u64>,
}

impl OrderedWriter {
    pub const fn new() -> Self {
        OrderedWriter { next: std::sync::atomic::AtomicU64::new(0), done: std::sync::Mutex::new(0) }
    }

    /// The number of the snapshot being taken now (call it where the snapshot is cloned, on the thread that decides the order).
    pub fn ticket(&self) -> u64 {
        self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    /// Writes the snapshot unless a newer one has been written. `Ok(false)`: dropped as stale.
    pub fn write(&self, ticket: u64, path: &Path, file: &PinFile) -> std::io::Result<bool> {
        let mut done = self.done.lock().unwrap_or_else(|p| p.into_inner());
        if ticket < *done {
            return Ok(false);
        }
        save(path, file)?;
        *done = ticket;
        Ok(true)
    }

    /// [`write`](Self::write) for a list `gone` was just unpinned from: its copy, if it is one of ours, is deleted once the list is on
    /// disk without it. A list that could not be written still has the pin after a restart, so then the copy stays.
    pub fn write_unpinned(&self, ticket: u64, path: &Path, file: &PinFile, gone: &str) -> std::io::Result<()> {
        self.write(ticket, path, file)?;
        if file.is_pinned(gone) { Ok(()) } else { remove_link(gone, &path.with_file_name(LINKS)) }
    }
}

impl Default for OrderedWriter {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes the file whole to a temporary file next to it and renames it over the old one, so a crash in the middle leaves the old list.
pub fn save(path: &Path, file: &PinFile) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(file.to_json().as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// The "All apps" entry of an app on the dock, by position in `apps`: the entry whose id is the app's AppUserModelID or program,
/// or whose id is that program under a known folder (`{GUID}\path`, as "All apps" names a program that has no AppUserModelID of
/// its own). `None`: the app is not in "All apps" (a program started from a folder of its own), so it cannot be pinned in Start.
/// Asks the shell for the known folders' places (quick): any thread.
/// Other targets are read in the background: reopen the menu when a first lookup has not answered yet.
pub fn app_for_dock(dock: &super::model::DockApp, apps: &[App]) -> Option<usize> {
    // (the name match is the weakest: it is wanted only for an app that carries its own identity — a pin of the dock's own
    // list, or a launch — never for a bare running process, whose name may be only its window's title)
    let (_, exe) = super::model::jump_identity(dock);
    let name = if dock.pinned || dock.launch.is_some() || exe.is_some() { dock.name.as_str() } else { "" };
    dock_app_in(&dock.key, name, dock.launch.as_ref(), apps, known_folder_id, cached_program).or_else(|| {
        // (a shortcut's app: the program its icon comes from)
        dock_app_in(&exe?.to_string_lossy(), name, None, apps, known_folder_id, cached_program)
    })
}

/// The "All apps" entry of a program file found by its name, by position in `apps`: the same ladder as [`app_for_dock`]
/// (its id, its program under a known folder, then a cached target for a matching path tail or — for a program only,
/// when `by_name` — display name). A tail or name only narrows the lookup: the full program path must agree.
/// `None`: no installed app is confirmed as that program yet,
/// so there is nothing to pin in Start (a Start tile is an app: it launches one program, it does not open a document).
pub fn app_for_path(path: &Path, by_name: bool, apps: &[App]) -> Option<usize> {
    let p = path.to_string_lossy().into_owned();
    let launch = super::model::Launch::Exe { path: path.to_path_buf(), args: String::new() };
    let name = if by_name {
        path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    } else {
        String::new()
    };
    dock_app_in(&p, &name, Some(&launch), apps, known_folder_id, cached_program)
}

fn dock_app_in(key: &str, name: &str, launch: Option<&super::model::Launch>, apps: &[App], expand: impl Fn(&str) -> Option<String>, program: impl Fn(&App) -> Option<String>) -> Option<usize> {
    use super::model::Launch;
    let mut names: Vec<String> = vec![key.to_string()];
    let mut exes: Vec<String> = Vec::new();
    match launch {
        Some(Launch::Packaged(aumid)) => names.push(aumid.clone()),
        Some(Launch::Exe { path, .. }) => {
            let p = path.to_string_lossy().into_owned();
            names.push(p.clone());
            exes.push(p);
        }
        Some(Launch::Link(_)) | None => {}
    }
    if key.contains('\\') || key.contains('/') {
        exes.push(key.to_string());
    }
    names.retain(|n| !n.is_empty());
    let named = |id: &str| names.iter().any(|n| same_id(id, n) || (Path::new(id).is_absolute() && Path::new(n).is_absolute() && same_program(id, n)));
    if let Some(i) = apps.iter().position(|a| named(&a.id)) {
        return Some(i);
    }
    if let Some(i) = apps.iter().position(|a| expand(&a.id).is_some_and(|p| named(&p))) {
        return Some(i);
    }
    exes.retain(|p| Path::new(p).is_absolute());
    if exes.is_empty() {
        return None;
    }
    // PR #1983: vendors can share both the program's tail and its display name. Only a confirmed full target can pin it.
    let wanted = fold(name);
    let mut found = None;
    for (i, app) in apps.iter().enumerate() {
        let tail_matches = exes.iter().any(|exe| {
            let tail = last_two_parts(exe);
            !tail.is_empty() && app.id.to_lowercase().replace('/', "\\").ends_with(&tail)
        });
        if !tail_matches && (wanted.is_empty() || fold(&app.name) != wanted) {
            continue;
        }
        // A different explicit program path already rules this entry out; do not replace it with weaker shell metadata.
        if (Path::new(&app.id).is_absolute() && !app.id.to_ascii_lowercase().ends_with(".lnk")) || expand(&app.id).is_some() {
            continue;
        }
        if program(app).is_some_and(|p| exes.iter().any(|exe| same_program(exe, &p))) {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    found
}

/// PR #1983: the shell returns ordinary targets and cannot read a shortcut through its extended path spelling.
fn program_path(path: &str) -> String {
    let path = path.replace('/', "\\");
    if path.get(..8).is_some_and(|p| p.eq_ignore_ascii_case(r"\\?\UNC\")) {
        return format!(r"\\{}", &path[8..]);
    }
    if let Some(rest) = path.strip_prefix(r"\\?\")
        && Path::new(rest).is_absolute()
    {
        return rest.to_string();
    }
    path
}

fn same_program(a: &str, b: &str) -> bool {
    crate::apps_direct::same_target(Path::new(&program_path(a)), Path::new(&program_path(b)))
}

enum ProgramState {
    Pending,
    Found(String),
    Missing,
}

type Programs = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, ProgramState)>>>;

fn cached_program(app: &App) -> Option<String> {
    static PROGRAMS: std::sync::OnceLock<Programs> = std::sync::OnceLock::new();
    program_in(app, PROGRAMS.get_or_init(Default::default), super::startapps::location)
}

/// PR #1983: menus call this on the UI thread, so even the first shell lookup must run elsewhere. A missing target proves nothing.
fn program_in(app: &App, programs: &Programs, read: impl FnOnce(&App) -> Option<std::path::PathBuf> + Send + 'static) -> Option<String> {
    use std::time::{Duration, Instant};
    let app = App { name: app.name.clone(), id: program_path(&app.id) };
    let key = app.id.to_lowercase();
    let at = Instant::now();
    {
        let mut memo = programs.lock().ok()?;
        if let Some((at, state)) = memo.get(&key) {
            match state {
                ProgramState::Pending => return None,
                ProgramState::Found(path) if at.elapsed() < Duration::from_secs(300) => return Some(path.clone()),
                // PR #1983: a busy shell can time out; retry soon, but never queue another job while one is pending.
                ProgramState::Missing if at.elapsed() < Duration::from_secs(2) => return None,
                _ => {}
            }
        }
        if memo.len() >= 256 && !memo.contains_key(&key) {
            // PR #1983: make room for new apps without evicting pending jobs and losing their deduplication.
            let oldest = memo.iter().filter(|(_, (_, state))| !matches!(state, ProgramState::Pending))
                .min_by_key(|(_, (at, _))| *at).map(|(key, _)| key.clone())?;
            memo.remove(&oldest);
        }
        memo.insert(key.clone(), (at, ProgramState::Pending));
    }
    let programs = programs.clone();
    std::thread::spawn(move || {
        let path = read(&app).map(|p| p.to_string_lossy().into_owned());
        if let Ok(mut memo) = programs.lock()
            && let Some(entry) = memo.get_mut(&key).filter(|e| e.0 == at && matches!(e.1, ProgramState::Pending))
        {
            *entry = (Instant::now(), path.map_or(ProgramState::Missing, ProgramState::Found));
        }
    });
    None
}

/// `{GUID}\rest` of an "All apps" id as a path: the known folder's place joined with the rest. `None` for any other id.
pub(super) fn known_folder_id(id: &str) -> Option<String> {
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    let (guid, rest) = id.strip_prefix('{')?.split_once("}\\")?;
    // (the few known folders' places are asked for once each: the dock's menu goes through every app of "All apps")
    static PLACES: std::sync::Mutex<Option<std::collections::HashMap<String, Option<String>>>> = std::sync::Mutex::new(None);
    let mut places = PLACES.lock().ok()?;
    let base = places.get_or_insert_with(Default::default).entry(guid.to_ascii_lowercase()).or_insert_with(|| {
        let guid = windows::core::GUID::try_from(guid).ok()?;
        unsafe {
            let p = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s
        }
    });
    let base = base.clone()?;
    Some(format!("{}\\{rest}", base.trim_end_matches('\\')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::model::{IconSource, Launch};

    fn app(name: &str, id: &str) -> App {
        App { name: name.into(), id: id.into() }
    }

    fn taskbar(name: &str, aumid: Option<&str>, exe: Option<&str>) -> PinnedApp {
        PinnedApp {
            name: name.into(),
            aumid: aumid.map(str::to_lowercase),
            exe: exe.map(str::to_lowercase),
            launch: Launch::Link(PathBuf::from(format!("{name}.lnk"))),
            icon: IconSource::File(PathBuf::from("x")),
        }
    }

    fn apps() -> Vec<App> {
        vec![
            app("Hesap Makinesi", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            app("Google Chrome", r"{6D809377-6AF0-444B-8957-A3773F02200E}\Google\Chrome\Application\chrome.exe"),
            app("Not Defteri", r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe"),
            app("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App"),
            app("Işık Ayarları", "isik"),
        ]
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-startpins-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A config folder with our folder of copies, and shortcuts of the user's in two folders outside it.
    fn with_links(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = tmp(name);
        for d in ["a", "b"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
            std::fs::write(dir.join(d).join("Phone.lnk"), format!("scrcpy.exe --{d}")).unwrap();
        }
        (dir.join(FILE), dir.join(LINKS), dir)
    }

    #[test]
    fn only_a_shortcut_can_be_pinned_by_its_file() {
        assert!(takes(Path::new(r"C:\x\Phone.lnk"), false) && takes(Path::new(r"C:\x\Phone.LNK"), false));
        assert!(!takes(Path::new(r"C:\x\notes.txt"), false) && !takes(Path::new(r"C:\x\tool.exe"), false));
        assert!(!takes(Path::new(r"C:\x\folder.lnk"), true));
    }

    #[test]
    fn each_shortcut_is_a_pin_of_its_own_and_the_very_same_one_only_once() {
        let (_, links, dir) = with_links("add");
        let (a, b) = (dir.join("a").join("Phone.lnk"), dir.join("b").join("Phone.lnk"));
        let mut f = PinFile::default();
        let first = f.add_path(&a, &links).unwrap().unwrap();
        // the same program and file name, other arguments: a second pin, and the first one's copy is left alone
        let second = f.add_path(&b, &links).unwrap().unwrap();
        assert_eq!((first.name.as_str(), second.name.as_str()), ("Phone", "Phone"));
        assert_eq!(std::fs::read(&first.id).unwrap(), std::fs::read(&a).unwrap());
        assert_eq!(std::fs::read(&second.id).unwrap(), std::fs::read(&b).unwrap());
        assert_eq!(f.add_path(&a, &links).unwrap(), None);
        assert_eq!(f.pins, [first.clone(), second]);
        assert_eq!(std::fs::read_dir(&links).unwrap().count(), 2, "the repeated one left no copy behind");
        // a copy that went missing: pinned again it is the same pin, and works
        std::fs::remove_file(&first.id).unwrap();
        assert_eq!(f.add_path(&a, &links).unwrap(), None);
        assert!(f.pins.len() == 2 && Path::new(&first.id).is_file());
        assert!(f.add_path(&dir.join("gone.lnk"), &links).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn our_shortcuts_are_shown_among_the_apps_and_a_start_menu_shortcut_that_is_gone_is_not() {
        let mut f = PinFile::default();
        f.pin(&app("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App"));
        f.pin(&app("Gone", r"C:\Start Menu\Programs\Gone.lnk"));
        let own = Pin { id: r"C:\cfg\start-pins\Phone.lnk".into(), name: "Phone".into(), folder: Some("Work".into()) };
        f.pins.push(own.clone());
        f.pin(&app("Hesap", "microsoft.windowscalculator_8wekyb3d8bbwe!app"));
        let shown = f.shown_apps(&apps());
        assert_eq!(shown.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Paint", "Phone", "Hesap Makinesi"]);
        assert_eq!(crate::dock::startdrag::shown_in(&f, &shown), [0, 2, 3]);
        assert_eq!(f.resolve(&shown).iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1, 2], "each tile finds its own app");
        // a version from before this reads the entry, does not show it, and writes it back
        assert_eq!(f.resolve(&apps()).len(), 2);
        assert_eq!(PinFile::parse(&f.to_json()), Some(f.clone()));
        // unpinned, its copy is gone: a second "Pin" on the same menu must not bring a dead tile
        assert!(f.unpin(&own.id) && !f.pin(&app("Phone", &own.id)));
    }

    #[test]
    fn unpinning_deletes_our_copy_once_the_list_is_written_and_never_the_original() {
        let (file, links, dir) = with_links("unpin");
        let original = dir.join("a").join("Phone.lnk");
        let mut f = PinFile::default();
        let pin = f.add_path(&original, &links).unwrap().unwrap();
        // (CopyFile hands the read-only mark on)
        let mut p = std::fs::metadata(&pin.id).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&pin.id, p).unwrap();
        f.unpin(&pin.id);
        let w = OrderedWriter::new();
        // the list cannot be written (a folder has its name): the pin is back after a restart, so its copy stays
        std::fs::create_dir(&file).unwrap();
        assert!(w.write_unpinned(w.ticket(), &file, &f, &pin.id).is_err());
        assert!(Path::new(&pin.id).is_file());
        std::fs::remove_dir(&file).unwrap();
        w.write_unpinned(w.ticket(), &file, &f, &pin.id).unwrap();
        assert!(!Path::new(&pin.id).exists() && original.is_file());
        assert!(w.write_unpinned(w.ticket(), &file, &f, &pin.id).is_ok(), "a missing copy never blocks unpinning");
        // nothing outside our own folder, whatever the id says
        let elsewhere = dir.join("other").join(LINKS);
        for d in [&elsewhere, &links.join(LINKS)] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("Phone.lnk"), "x").unwrap();
        }
        std::fs::write(links.join("notes.txt"), "x").unwrap();
        for id in [original, elsewhere.join("Phone.lnk"), links.join(LINKS).join("Phone.lnk"), links.join("notes.txt"), links.join("..").join("a").join("Phone.lnk")] {
            w.write_unpinned(w.ticket(), &file, &f, &id.to_string_lossy()).unwrap();
            assert!(id.is_file(), "{id:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_sweep_deletes_only_copies_that_no_pin_file_names() {
        let (file, links, dir) = with_links("sweep");
        sweep_links(&file, Duration::ZERO);
        std::fs::create_dir_all(&links).unwrap();
        let list = |names: &[&str]| PinFile { pins: names.iter().map(|n| Pin { id: format!(r"D:\moved\start-pins\{n}"), name: "x".into(), folder: None }).collect(), ..Default::default() };
        let left = || {
            let mut v: Vec<String> = std::fs::read_dir(&links).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };
        for n in ["Backup.lnk", "Left.lnk", "Pinned.lnk", "notes.txt"] {
            std::fs::write(links.join(n), "x").unwrap();
        }
        save(&file, &list(&["pinned.LNK"])).unwrap();
        save(&dir.join("start-pins.json.bak"), &list(&["Backup.lnk"])).unwrap();
        // a list that cannot be read, or one with a pin that cannot: it may name any of them
        for bad in ["{ half", r#"{"pins":[{"id":5}]}"#] {
            std::fs::write(dir.join("start-pins.json.broken"), bad).unwrap();
            sweep_links(&file, Duration::ZERO);
            assert_eq!(left().len(), 4, "{bad}");
        }
        std::fs::remove_file(dir.join("start-pins.json.broken")).unwrap();
        sweep_links(&file, Duration::from_secs(3600));
        assert_eq!(left().len(), 4, "made just now");
        sweep_links(&file, Duration::ZERO);
        assert_eq!(left(), ["Backup.lnk", "Pinned.lnk", "notes.txt"]);
        assert!(dir.join("a").join("Phone.lnk").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_is_a_first_run_and_an_unreadable_one_is_not() {
        let dir = tmp("loaded");
        let path = dir.join(FILE);
        assert_eq!(load_checked(&path), Loaded::Absent);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{ this is not json").unwrap();
        assert_eq!(load_checked(&path), Loaded::Unreadable);
        assert_eq!(load(&path), None);
        let mut f = PinFile::default();
        f.pin(&app("Paint", "p!App"));
        save(&path, &f).unwrap();
        assert_eq!(load_checked(&path), Loaded::Found(f));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_plan_never_seeds_over_a_users_list_and_sets_an_unreadable_file_aside() {
        let mut mine = PinFile::default();
        mine.pin(&app("Paint", "p!App"));
        mine.seeded = true;
        // the user's own list is used as it is, whether or not the app list is known
        assert_eq!(plan(Loaded::Found(mine.clone()), false), Plan::Use(mine.clone()));
        assert_eq!(plan(Loaded::Found(mine.clone()), true), Plan::Use(mine));
        // nothing is decided before the apps are known
        for l in [Loaded::Absent, Loaded::Unreadable, Loaded::Found(PinFile::default())] {
            assert_eq!(plan(l, false), Plan::Wait);
        }
        assert_eq!(plan(Loaded::Absent, true), Plan::Seed { base: PinFile::default(), set_aside: false });
        assert_eq!(plan(Loaded::Found(PinFile::default()), true), Plan::Seed { base: PinFile::default(), set_aside: false });
        // a file that is there and cannot be read may hold pins: moved aside before anything is written
        assert_eq!(plan(Loaded::Unreadable, true), Plan::Seed { base: PinFile::default(), set_aside: true });
    }

    #[test]
    fn a_seeding_whose_taskbar_read_failed_is_not_marked_as_done() {
        let pins = vec![taskbar("Paint", None, None)];
        let done = seeded_file(PinFile::default(), Some(&pins), &apps()).unwrap();
        assert!(done.seeded);
        assert_eq!(done.pins.len(), 1);
        // the shell thread did not answer: no file to write, so the next opening seeds for real
        assert_eq!(seeded_file(PinFile::default(), None, &apps()), None);
        // a taskbar with no pins at all is a real answer: seeded, empty
        let empty = seeded_file(PinFile::default(), Some(&[]), &apps()).unwrap();
        assert!(empty.seeded && empty.pins.is_empty());
    }

    #[test]
    fn an_unreadable_file_is_moved_aside_without_overwriting_an_earlier_one() {
        let dir = tmp("aside");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        std::fs::write(&path, "one").unwrap();
        let a = set_aside(&path).unwrap();
        assert!(!path.exists() && a.exists());
        std::fs::write(&path, "two").unwrap();
        let b = set_aside(&path).unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_quick_saves_leave_the_later_list_even_when_the_older_thread_runs_last() {
        let dir = tmp("ordered");
        let path = dir.join(FILE);
        let w = OrderedWriter::new();
        let (first, second) = (w.ticket(), w.ticket());
        let mut a = PinFile::default();
        a.pin(&app("A", "a!App"));
        let mut b = a.clone();
        b.pin(&app("B", "b!App"));
        // the newer snapshot is written first, then the older thread gets its turn
        assert!(w.write(second, &path, &b).unwrap());
        assert!(!w.write(first, &path, &a).unwrap(), "the stale snapshot is dropped");
        assert_eq!(load(&path).unwrap().pins.len(), 2);
        // the usual order works too
        let third = w.ticket();
        assert!(w.write(third, &path, &a).unwrap());
        assert_eq!(load(&path).unwrap().pins.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pin_file_survives_a_round_trip_through_text() {
        let f = PinFile {
            version: 1,
            seeded: true,
            pins: vec![Pin { id: "Microsoft.Paint_8wekyb3d8bbwe!App".into(), name: "Paint".into(), folder: None }, Pin { id: r"{6D809377}\Notepad++\notepad++.exe".into(), name: "Notepad++".into(), folder: None }, Pin { id: "isik".into(), name: "Işık Ayarları".into(), folder: None }],
        };
        assert_eq!(PinFile::parse(&f.to_json()), Some(f));
    }

    #[test]
    fn the_file_on_disk_is_written_whole_and_read_back() {
        let dir = tmp("disk");
        let path = dir.join(FILE);
        assert_eq!(load(&path), None, "no file yet");
        let mut f = PinFile::default();
        f.pin(&app("Paint", "p!App"));
        f.seeded = true;
        save(&path, &f).unwrap();
        assert_eq!(load(&path), Some(f.clone()));
        // a second save replaces it, and no temporary file is left behind
        f.pin(&app("Calc", "c!App"));
        save(&path, &f).unwrap();
        assert_eq!(load(&path).unwrap().pins.len(), 2);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec![FILE.to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_that_is_not_a_pin_file_is_not_one_and_a_bad_entry_costs_only_itself() {
        assert_eq!(PinFile::parse("not json"), None);
        assert_eq!(PinFile::parse("[1,2]"), None);
        let f = PinFile::parse(r#"{"version":1,"seeded":true,"pins":[{"id":"a","name":"A"},{"id":5},{"name":"no id"},{"id":"  ","name":"blank"},{"id":"A","name":"again"},{"id":"b","name":"B"}]}"#).unwrap();
        assert!(f.seeded);
        assert_eq!(f.pins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a", "b"], "the unreadable, blank and repeated ones are gone");
        // a file from the future with no pins key at all
        let g = PinFile::parse(r#"{"version":9}"#).unwrap();
        assert!(g.pins.is_empty() && !g.seeded && g.version == 9);
    }

    #[test]
    fn pinning_and_unpinning_keep_the_order_and_never_repeat() {
        let mut f = PinFile::default();
        assert!(f.pin(&app("A", "a!App")));
        assert!(f.pin(&app("B", "b!App")));
        assert!(!f.pin(&app("A again", "A!APP")), "the same app in another case");
        assert_eq!(f.pins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert!(f.is_pinned("B!app"));
        assert!(f.unpin("a!app"));
        assert!(!f.unpin("a!app"));
        assert_eq!(f.pins.len(), 1);
    }

    #[test]
    fn an_uninstalled_app_stays_in_the_file_and_out_of_the_grid() {
        let mut f = PinFile::default();
        f.pin(&app("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App"));
        f.pin(&app("Gone", "gone!App"));
        f.pin(&app("Hesap", "microsoft.windowscalculator_8wekyb3d8bbwe!app"));
        let shown = f.resolve(&apps());
        assert_eq!(shown.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [3, 0], "in the file's order, the missing one skipped");
        assert_eq!(f.pins.len(), 3, "nothing is deleted for being missing");
    }

    #[test]
    fn the_first_seeding_takes_the_taskbars_pins_in_its_order_by_id_program_or_name() {
        let pins = vec![
            // by AppUserModelID (the pin keeps it lower case)
            taskbar("Hesap Makinesi", Some("microsoft.windowscalculator_8wekyb3d8bbwe!app"), None),
            // by program: the tail of the path ends the app's id
            taskbar("Chrome", None, Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe")),
            // by name, in Turkish letters
            taskbar("işık ayarları", None, None),
            // something that is not in the list: skipped
            taskbar("Unknown", Some("nothing"), Some(r"C:\Nowhere\none.exe")),
            // the same app again (a second shortcut): once
            taskbar("Hesap Makinesi", None, None),
            taskbar("Paint", None, None),
        ];
        let got = seed(&pins, &apps());
        assert_eq!(got.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Hesap Makinesi", "Google Chrome", "Işık Ayarları", "Paint"]);
        assert_eq!(got[1].id, r"{6D809377-6AF0-444B-8957-A3773F02200E}\Google\Chrome\Application\chrome.exe");
    }

    #[test]
    fn a_bare_file_name_is_too_weak_to_match_a_program_by() {
        let pins = vec![taskbar("Whatever", None, Some("notepad.exe"))];
        assert!(seed(&pins, &apps()).is_empty(), "only its name could match, and it does not");
        assert_eq!(last_two_parts("notepad.exe"), "");
        assert_eq!(last_two_parts(r"C:\A\b.exe"), r"\a\b.exe");
    }

    #[test]
    fn seeding_stops_at_the_cap() {
        let many: Vec<App> = (0..40).map(|i| app(&format!("App{i}"), &format!("id{i}"))).collect();
        let pins: Vec<PinnedApp> = (0..40).map(|i| taskbar(&format!("App{i}"), None, None)).collect();
        assert_eq!(seed(&pins, &many).len(), SEED_MAX);
    }

    #[test]
    fn same_stem_apps_in_different_vendor_folders_keep_their_exact_identity_in_either_order() {
        let a = app("Tool", r"C:\VendorA\Tool\tool.exe");
        let b = app("Tool", r"C:\VendorB\Tool\tool.exe");
        for apps in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
            for wanted in [&a, &b] {
                let launch = Launch::Exe { path: PathBuf::from(&wanted.id), args: String::new() };
                let found = dock_app_in(&wanted.id, "Tool", Some(&launch), &apps, |_| None, |_| None).unwrap();
                assert_eq!(apps[found].id, wanted.id);
            }
        }
    }

    #[test]
    fn same_stem_apps_do_not_match_another_vendor_or_an_unknown_install_in_either_order() {
        let a = app("Tool", r"C:\VendorA\Tool\tool.exe");
        let b = app("Tool", r"C:\VendorB\Tool\tool.exe");
        for apps in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()], vec![b]] {
            let path = if apps.len() == 1 { &a.id } else { r"D:\VendorC\Tool\tool.exe" };
            let launch = Launch::Exe { path: PathBuf::from(path), args: String::new() };
            assert_eq!(dock_app_in(path, "Tool", Some(&launch), &apps, |_| None, |_| None), None, "a shared tail and name do not confirm the vendor");
        }
    }

    #[test]
    fn identical_display_names_and_bare_ids_do_not_confirm_a_program_in_either_order() {
        let a = app("Tool", "VendorA.Tool");
        let b = app("Tool", "VendorB.Tool");
        let launch = Launch::Exe { path: PathBuf::from(r"C:\VendorA\Tool\tool.exe"), args: String::new() };
        for apps in [vec![a.clone(), b.clone()], vec![b, a.clone()], vec![a]] {
            assert_eq!(dock_app_in("unknown", "Tool", Some(&launch), &apps, |_| None, |_| None), None);
            assert_eq!(dock_app_in("unknown", "Tool", None, &apps, |_| None, |_| None), None, "a unique name still has no path evidence");
        }
    }

    #[test]
    fn known_folder_expansion_compares_the_full_vendor_path_before_any_shared_tail() {
        let a = app("Tool", r"{PF}\VendorA\Tool\tool.exe");
        let b = app("Tool", r"{PF}\VendorB\Tool\tool.exe");
        let expand = |id: &str| id.strip_prefix(r"{PF}\").map(|r| format!(r"C:\Program Files\{r}"));
        for apps in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
            for wanted in [&a, &b] {
                let path = expand(&wanted.id).unwrap();
                let launch = Launch::Exe { path: PathBuf::from(&path), args: String::new() };
                let found = dock_app_in(&path, "Tool", Some(&launch), &apps, expand, |_| None).unwrap();
                assert_eq!(apps[found].id, wanted.id);
            }
            assert_eq!(dock_app_in(r"D:\VendorC\Tool\tool.exe", "Tool", None, &apps, expand, |_| None), None);
            assert_eq!(dock_app_in(r"C:\Program Files\VendorA\Tool\tool.exe", "Tool", None, &apps, |_| None, |_| None), None, "an unexpanded folder does not confirm a path");
        }
    }

    #[test]
    fn exact_ids_and_launch_identities_take_precedence_over_same_named_apps() {
        let apps = [app("Tool", "VendorB.Tool!App"), app("Tool", "VendorA.Tool!App")];
        assert_eq!(dock_app_in("vendora.tool!app", "Tool", None, &apps, |_| None, |_| None), Some(1));
        let launch = Launch::Packaged("VENDORA.TOOL!APP".into());
        assert_eq!(dock_app_in("unknown", "Tool", Some(&launch), &apps, |_| None, |_| None), Some(1));
        let apps = [app("Tool", r"C:\VendorB\Tool\tool.exe"), app("Tool", r"C:\VendorA\Tool\tool.exe")];
        let launch = Launch::Exe { path: PathBuf::from(r"C:\VendorA\Tool\tool.exe"), args: String::new() };
        assert_eq!(dock_app_in("unknown", "Tool", Some(&launch), &apps, |_| None, |_| None), Some(1));
    }

    #[test]
    fn a_dock_app_is_found_in_all_apps_by_its_id_or_its_program_under_a_known_folder() {
        let apps = [app("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App"), app("Notepad++", r"{PF}\Notepad++\notepad++.exe"), app("Chrome", "Chrome")];
        let expand = |id: &str| id.strip_prefix(r"{PF}\").map(|r| format!(r"C:\Program Files\{r}"));
        let exe = Launch::Exe { path: PathBuf::from(r"C:\Program Files\Notepad++\notepad++.exe"), args: String::new() };
        assert_eq!(dock_app_in("microsoft.paint_8wekyb3d8bbwe!app", "", None, &apps, expand, |_| None), Some(0), "the AppUserModelID, in any case");
        assert_eq!(dock_app_in(r"c:\program files\notepad++\notepad++.exe", "", Some(&exe), &apps, expand, |_| None), Some(1), "the program under a known folder");
        assert_eq!(dock_app_in("chrome", "", Some(&Launch::Link(PathBuf::from(r"C:\x\Chrome.lnk"))), &apps, expand, |_| None), Some(2));
        let portable = Launch::Exe { path: PathBuf::from(r"D:\tools\x.exe"), args: String::new() };
        assert_eq!(dock_app_in(r"d:\tools\x.exe", "", Some(&portable), &apps, expand, |_| None), None, "a program not in All apps");
        assert_eq!(dock_app_in(r"d:\tools\x.exe", "Chrome", Some(&portable), &apps, expand, |_| None), None, "a dock pin's name cannot confirm another program");
        assert_eq!(dock_app_in(r"d:\tools\x.exe", "GitHub - Chrome - some window title", Some(&portable), &apps, expand, |_| None), None, "a window title is not a name to match by");
    }

    #[test]
    fn a_per_user_install_is_found_by_its_name_only_when_its_target_confirms_the_full_path() {
        let apps = [
            app("Brave", "Brave"),
            app("NVIDIA Broadcast", "NVIDIA Broadcast "),
            app("Notepad++", r"C:\Vendor\Notepad++\notepad++.exe"),
        ];
        let brave = Launch::Exe { path: PathBuf::from(r"C:\Users\x\AppData\Local\Programs\Brave\brave.exe"), args: String::new() };
        let nvidia = Launch::Exe {
            path: PathBuf::from(r"C:\Program Files\NVIDIA Corporation\NVIDIA Broadcast\NVIDIA Broadcast.exe"),
            args: String::new(),
        };
        let program = |app: &App| match app.id.as_str() {
            "Brave" => Some(r"C:\Users\x\AppData\Local\Programs\Brave\brave.exe".to_string()),
            "NVIDIA Broadcast " => Some(r"C:\Program Files\NVIDIA Corporation\NVIDIA Broadcast\NVIDIA Broadcast.exe".to_string()),
            _ => None,
        };
        assert_eq!(
            dock_app_in(r"c:\users\x\appdata\local\programs\brave\brave.exe", "Brave", Some(&brave), &apps, |_| None, program),
            Some(0),
            "a bare per-user id is reached through its confirmed target"
        );
        assert_eq!(
            dock_app_in(r"c:\users\x\appdata\local\programs\brave\brave.exe", "Brave", Some(&brave), &apps, |_| None, |_| None),
            None,
            "an unavailable or pending target is not guessed"
        );
        assert_eq!(
            dock_app_in(r"c:\program files\nvidia corporation\nvidia broadcast\nvidia broadcast.exe", "NVIDIA Broadcast", Some(&nvidia), &apps, |_| None, program),
            Some(1),
            "the target confirms an opaque id even when it carries a trailing space"
        );
        let np = Launch::Exe { path: PathBuf::from(r"D:\tools\Notepad++\notepad++.exe"), args: String::new() };
        assert_eq!(
            dock_app_in(r"d:\tools\notepad++\notepad++.exe", "NP++", Some(&np), &apps, |_| None, program),
            None,
            "a matching tail under another folder is a different installation"
        );
    }

    #[test]
    fn cached_targets_disambiguate_same_named_per_user_apps_in_either_order() {
        let a = app("Tool", "VendorA.Tool");
        let b = app("Tool", "VendorB.Tool");
        let target_a = r"C:\VendorA\Tool\tool.exe";
        let target_b = r"C:\VendorB\Tool\tool.exe";
        for apps in [vec![a.clone(), b.clone()], vec![b, a.clone()]] {
            let program = |app: &App| Some(if app.id == a.id { target_a } else { target_b }.to_string());
            let found = dock_app_in(target_a, "Tool", None, &apps, |_| None, program).unwrap();
            assert_eq!(apps[found].id, a.id);
            assert_eq!(dock_app_in(target_a, "Tool", None, &apps, |_| None, |_| Some(target_b.into())), None, "the wrong vendor's cached path is rejected");
            assert_eq!(dock_app_in(target_a, "Tool", None, &apps, |_| None, |_| Some(target_a.into())), None, "two confirmed entries for the same program remain ambiguous");
        }
    }

    #[test]
    fn full_paths_and_cached_targets_accept_case_and_slash_variants() {
        let path = r"c:/vendora/tool/TOOL.exe";
        let apps = [app("Tool", r"C:\VendorA\Tool\tool.exe")];
        assert_eq!(dock_app_in(path, "Tool", None, &apps, |_| None, |_| panic!("an exact path needs no metadata")), Some(0));
        let apps = [app("Tool", "VendorA.Tool")];
        assert_eq!(dock_app_in(path, "Tool", None, &apps, |_| None, |_| Some(r"C:\VendorA\Tool\tool.exe".into())), Some(0));
        let apps = [app("Tool", r"{PF}\VendorA\Tool\tool.exe")];
        let expand = |id: &str| id.strip_prefix(r"{PF}\").map(|r| format!(r"C:\Program Files\{r}"));
        assert_eq!(dock_app_in("c:/program files/vendora/tool/TOOL.exe", "Tool", None, &apps, expand, |_| panic!("an expanded path needs no metadata")), Some(0));
    }

    #[test]
    fn a_different_explicit_path_is_not_overruled_by_cached_metadata() {
        let apps = [app("Tool", r"C:\VendorB\Tool\tool.exe"), app("Tool", r"{PF}\VendorB\Tool\tool.exe")];
        let expand = |id: &str| id.strip_prefix(r"{PF}\").map(|r| format!(r"C:\Program Files\{r}"));
        assert_eq!(dock_app_in(r"C:\VendorA\Tool\tool.exe", "Tool", None, &apps, expand, |_| panic!("a different explicit folder already rules this app out")), None);
    }

    #[test]
    fn extended_program_paths_compare_with_shell_targets_without_losing_the_vendor() {
        let a = r"C:\VendorA\Tool\tool.exe";
        let extended = r"\\?\C:\VendorA\Tool\tool.exe";
        assert!(same_program(a, extended));
        assert!(same_program(r"\\server\share\VendorA\Tool\tool.exe", r"\\?\UNC\server\share\VendorA\Tool\tool.exe"));
        assert!(!same_program(a, r"\\?\C:\VendorB\Tool\tool.exe"));
        assert!(!same_program("", ""));
        assert_eq!(program_path(r"\\?\C:\VendorA\Tool.lnk"), r"C:\VendorA\Tool.lnk");
        let apps = [app("Tool", a)];
        assert_eq!(dock_app_in(extended, "Tool", None, &apps, |_| None, |_| panic!("the complete path already matches")), Some(0));
        let apps = [app("Tool", "VendorA.Tool")];
        assert_eq!(dock_app_in(extended, "Tool", None, &apps, |_| None, |_| Some(a.into())), Some(0));
        assert_eq!(dock_app_in(a, "Tool", None, &apps, |_| None, |_| Some(extended.into())), Some(0));
    }

    #[test]
    fn the_program_cache_never_waits_for_the_shell_or_queues_the_same_lookup_twice() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        let programs = Programs::default();
        let app = app("Tool", "VendorA.Tool");
        let (started, running) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let owner = std::thread::current().id();
        assert_eq!(program_in(&app, &programs, move |_| {
            assert_ne!(std::thread::current().id(), owner);
            started.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            Some(PathBuf::from(r"C:\VendorA\Tool\tool.exe"))
        }), None);
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(program_in(&app, &programs, |_| panic!("the lookup is already pending")), None);
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if program_in(&app, &programs, |_| panic!("the target is already cached")).is_some() {
                break;
            }
            assert!(Instant::now() < until, "the background target should arrive");
            std::thread::yield_now();
        }
        assert_eq!(program_in(&app, &programs, |_| panic!("the target is already cached")), Some(r"C:\VendorA\Tool\tool.exe".into()));
    }

    #[test]
    fn expired_targets_are_not_used_while_the_background_refresh_runs() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        let programs = Programs::default();
        let app = app("Tool", "VendorA.Tool");
        programs.lock().unwrap().insert(app.id.to_lowercase(), (Instant::now() - Duration::from_secs(301), ProgramState::Found(r"C:\Old\Tool\tool.exe".into())));
        let (release, wait) = mpsc::channel();
        assert_eq!(program_in(&app, &programs, move |_| {
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            Some(PathBuf::from(r"C:\New\Tool\tool.exe"))
        }), None, "a stale cached path is never used for pinning");
        assert_eq!(program_in(&app, &programs, |_| panic!("the refresh is already pending")), None);
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(path) = program_in(&app, &programs, |_| panic!("the refreshed target is already cached")) {
                assert_eq!(path, r"C:\New\Tool\tool.exe");
                break;
            }
            assert!(Instant::now() < until, "the refreshed target should arrive");
            std::thread::yield_now();
        }
    }

    fn wait_for_program_result(programs: &Programs, app: &App) -> Option<String> {
        use std::time::{Duration, Instant};
        let key = program_path(&app.id).to_lowercase();
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match &programs.lock().unwrap().get(&key).unwrap().1 {
                ProgramState::Found(path) => return Some(path.clone()),
                ProgramState::Missing => return None,
                ProgramState::Pending => {}
            }
            assert!(Instant::now() < until, "the background lookup should complete");
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_completed_missing_target_retries_after_a_short_backoff() {
        use std::time::{Duration, Instant};
        let programs = Programs::default();
        let app = app("Tool", "VendorA.Tool");
        let key = app.id.to_lowercase();
        assert_eq!(program_in(&app, &programs, |_| None), None);
        assert_eq!(wait_for_program_result(&programs, &app), None);
        let completed = programs.lock().unwrap()[&key].0;
        for _ in 0..32 {
            assert_eq!(program_in(&app, &programs, |_| panic!("a fresh miss must back off")), None);
        }
        {
            let mut memo = programs.lock().unwrap();
            let entry = memo.get_mut(&key).unwrap();
            assert_eq!(entry.0, completed, "the backoff must not start more jobs");
            assert!(matches!(entry.1, ProgramState::Missing));
            entry.0 = Instant::now() - Duration::from_secs(3);
        }
        let target = r"C:\VendorA\Tool\tool.exe";
        assert_eq!(program_in(&app, &programs, move |_| Some(PathBuf::from(target))), None);
        assert_eq!(wait_for_program_result(&programs, &app), Some(target.into()));
        assert_eq!(program_in(&app, &programs, |_| panic!("a successful retry stays cached")), Some(target.into()));
    }

    #[test]
    fn even_an_old_pending_target_keeps_its_job_and_does_not_retry() {
        use std::time::{Duration, Instant};
        let programs = Programs::default();
        let app = app("Tool", "VendorA.Tool");
        let key = app.id.to_lowercase();
        let owner = Instant::now() - Duration::from_secs(301);
        programs.lock().unwrap().insert(key.clone(), (owner, ProgramState::Pending));
        for _ in 0..32 {
            assert_eq!(program_in(&app, &programs, |_| panic!("the old job is still pending")), None);
        }
        let memo = programs.lock().unwrap();
        assert_eq!(memo.len(), 1);
        assert_eq!(memo[&key].0, owner, "pending work cannot expire and be queued again");
        assert!(matches!(memo[&key].1, ProgramState::Pending));
    }

    #[test]
    fn equivalent_program_spellings_share_pending_and_completed_targets() {
        use std::sync::mpsc;
        use std::time::Duration;
        for variants in [
            [r"C:\VendorA\Tool.lnk", r"c:/vendora/TOOL.lnk", r"\\?\C:\VendorA\Tool.lnk"],
            [r"\\server\share\Tool.lnk", r"//SERVER/share/TOOL.lnk", r"\\?\uNc\server\share\Tool.lnk"],
        ] {
            let programs = Programs::default();
            let first = app("Tool", variants[2]);
            let (started, running) = mpsc::channel();
            let (release, wait) = mpsc::channel();
            assert_eq!(program_in(&first, &programs, move |app| {
                started.send(app.id.clone()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                Some(PathBuf::from(r"C:\VendorA\Tool\tool.exe"))
            }), None);
            assert_eq!(running.recv_timeout(Duration::from_secs(5)).unwrap(), variants[0], "the key and shell input use the same normalized path");
            let key = program_path(&first.id).to_lowercase();
            let owner = programs.lock().unwrap()[&key].0;
            for id in variants {
                assert_eq!(program_in(&app("Tool", id), &programs, |_| panic!("an equivalent lookup is pending")), None);
            }
            {
                let memo = programs.lock().unwrap();
                assert_eq!(memo.len(), 1);
                assert_eq!(memo[&key].0, owner);
                assert!(matches!(memo[&key].1, ProgramState::Pending));
            }
            release.send(()).unwrap();
            let target = wait_for_program_result(&programs, &first);
            assert_eq!(target, Some(r"C:\VendorA\Tool\tool.exe".into()));
            for id in variants {
                assert_eq!(program_in(&app("Tool", id), &programs, |_| panic!("an equivalent target is cached")), target);
            }
            assert_eq!(programs.lock().unwrap().len(), 1);
        }
    }

    #[test]
    fn a_full_completed_cache_evicts_its_oldest_result_for_a_new_app() {
        use std::time::{Duration, Instant};
        let programs = Programs::default();
        let now = Instant::now();
        for i in 0..256 {
            let at = if i == 0 { now - Duration::from_secs(1) } else { now };
            let state = if i % 2 == 0 { ProgramState::Found(r"C:\Tool.exe".into()) } else { ProgramState::Missing };
            programs.lock().unwrap().insert(format!("app{i}"), (at, state));
        }
        let app = app("New Tool", "New.Tool");
        assert_eq!(program_in(&app, &programs, |_| Some(PathBuf::from(r"C:\New\Tool.exe"))), None);
        assert_eq!(wait_for_program_result(&programs, &app), Some(r"C:\New\Tool.exe".into()));
        let memo = programs.lock().unwrap();
        assert_eq!(memo.len(), 256);
        assert!(!memo.contains_key("app0"));
        assert!((1..256).all(|i| memo.contains_key(&format!("app{i}"))));
    }

    #[test]
    fn a_full_pending_cache_waits_for_a_completion_before_accepting_a_new_app() {
        use std::time::{Duration, Instant};
        let programs = Programs::default();
        let owner = Instant::now() - Duration::from_secs(301);
        for i in 0..256 {
            programs.lock().unwrap().insert(format!("app{i}"), (owner, ProgramState::Pending));
        }
        let app = app("New Tool", "New.Tool");
        assert_eq!(program_in(&app, &programs, |_| panic!("all slots still own pending work")), None);
        {
            let mut memo = programs.lock().unwrap();
            assert_eq!(memo.len(), 256);
            assert!(!memo.contains_key("new.tool"));
            assert!(memo.values().all(|(at, state)| *at == owner && matches!(state, ProgramState::Pending)));
            memo.insert("app0".into(), (Instant::now(), ProgramState::Missing));
        }
        assert_eq!(program_in(&app, &programs, |_| Some(PathBuf::from(r"C:\New\Tool.exe"))), None);
        assert_eq!(wait_for_program_result(&programs, &app), Some(r"C:\New\Tool.exe".into()));
        let memo = programs.lock().unwrap();
        assert_eq!(memo.len(), 256);
        assert!(!memo.contains_key("app0"), "even older pending jobs must survive eviction");
        assert!((1..256).all(|i| matches!(memo[&format!("app{i}")].1, ProgramState::Pending)));
    }

    #[test]
    fn a_stale_background_job_cannot_replace_a_newer_entry() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        let programs = Programs::default();
        let app = app("Tool", "VendorA.Tool");
        let (release, wait) = mpsc::channel();
        assert_eq!(program_in(&app, &programs, move |_| {
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            Some(PathBuf::from(r"C:\Old\Tool.exe"))
        }), None);
        let key = app.id.to_lowercase();
        let owner = programs.lock().unwrap()[&key].0 + Duration::from_secs(1);
        programs.lock().unwrap().insert(key.clone(), (owner, ProgramState::Pending));
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while std::sync::Arc::strong_count(&programs) > 1 {
            assert!(Instant::now() < until, "the stale job should finish");
            std::thread::yield_now();
        }
        let memo = programs.lock().unwrap();
        assert_eq!(memo[&key].0, owner);
        assert!(matches!(memo[&key].1, ProgramState::Pending));
    }

    /// This PC's taskbar pins against its "All apps": which of them the dock's menu could pin in Start. A look, not a check.
    #[test]
    #[ignore]
    fn the_taskbars_apps_in_all_apps_on_this_pc() {
        crate::shell::ensure_com();
        let apps = crate::apps::list().unwrap();
        let items = crate::dock::model::merge(&crate::dock::pins::read_pins(), Vec::new(), 0);
        for it in items {
            if let crate::dock::model::DockItem::App(a) = it {
                let found = app_for_dock(&a, &apps).map(|i| apps[i].id.clone());
                println!("{:<40} key={:<70} -> {:?}", a.name, a.key, found);
            }
        }
    }
}
