//! Per-folder layout memory (Settings → Layout → "Sync layout across folders" off): each
//! folder remembers its view, sort and grouping, like Files. Stored in
//! `%APPDATA%\rustyfiles\layouts.json`, written in the background after a change.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{OnceLock, mpsc};

use gpui::*;
use serde::{Deserialize, Serialize};

/// In memory a layout holds any sort key. On disk (`FolderLayoutFile`) the keys added later (tag,
/// path, sync) are written as `sort = "Name"` plus `sort_x = "tag"` etc., so that an OLDER build,
/// which has no such variants, still parses the whole file and sorts that folder by name; a
/// layout file written before `sort_x` existed has none and reads as before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "FolderLayoutFile", into = "FolderLayoutFile")]
pub struct FolderLayout {
    /// 0 details, 1 grid, 2 columns
    pub view: u8,
    pub sort: rf_core::SortKey,
    pub desc: bool,
    pub dirs_first: bool,
    #[serde(default)]
    pub files_first: bool,
    /// "Size" slider: Details row height / grid tile size (indices).
    #[serde(default = "default_row")]
    pub row_size: u8,
    #[serde(default = "default_grid")]
    pub grid_size: u8,
    /// 0 none, 1 name, 2 type, 3 modified, 4 size
    pub group: u8,
    /// The keys after `sort` when the list is sorted by several columns (Shift+click on headers).
    pub then: rf_core::SortThen,
    pub sort_property: Option<String>,
    pub group_property: Option<String>,
    /// The user turned grouping off in the Photos layout: entering Photos must not put the Month
    /// grouping back on (issue 3848). A file without it reads as false.
    pub photo_group_off: bool,
    /// Keeps this folder's layout (view, sort, group-by) even when "Use the same layout and
    /// sorting in all folders" (`sync_layout`) is on.
    pub pinned: bool,
}

/// The shape in the file. `sort` is always a key every build knows; `sort_x` names a newer one.
#[derive(Serialize, Deserialize)]
struct FolderLayoutFile {
    view: u8,
    sort: rf_core::SortKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sort_x: Option<String>,
    desc: bool,
    dirs_first: bool,
    #[serde(default)]
    files_first: bool,
    #[serde(default = "default_row")]
    row_size: u8,
    #[serde(default = "default_grid")]
    grid_size: u8,
    group: u8,
    /// The keys after `sort` (Details sorted by several columns). An older build does not know
    /// the field and sorts by the first key alone; a file without it reads as no further keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    then: Vec<(rf_core::SortKey, rf_core::SortDir)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sort_property: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group_property: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    photo_group_off: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
}

impl From<FolderLayout> for FolderLayoutFile {
    fn from(l: FolderLayout) -> Self {
        let (sort, sort_x) = l.sort.stored();
        FolderLayoutFile {
            view: l.view,
            sort,
            sort_x: sort_x.map(str::to_string),
            desc: l.desc,
            dirs_first: l.dirs_first,
            files_first: l.files_first,
            row_size: l.row_size,
            grid_size: l.grid_size,
            group: l.group,
            then: l.then.to_list(),
            sort_property: l.sort_property,
            group_property: l.group_property,
            photo_group_off: l.photo_group_off,
            pinned: l.pinned,
        }
    }
}

impl From<FolderLayoutFile> for FolderLayout {
    fn from(f: FolderLayoutFile) -> Self {
        let sort = rf_core::SortKey::from_stored(f.sort, f.sort_x.as_deref());
        FolderLayout {
            view: f.view,
            sort,
            then: rf_core::SortThen::from_list(sort, &f.then),
            desc: f.desc,
            dirs_first: f.dirs_first,
            files_first: f.files_first,
            row_size: f.row_size,
            grid_size: f.grid_size,
            group: f.group,
            sort_property: f.sort_property,
            group_property: f.group_property,
            photo_group_off: f.photo_group_off,
            pinned: f.pinned,
        }
    }
}

fn default_row() -> u8 {
    1
}
fn default_grid() -> u8 {
    2
}

#[derive(Default)]
struct Layouts {
    map: HashMap<String, FolderLayout>,
    loaded: bool,
    dirty_gen: u64,
}
impl Global for Layouts {}

const MAX: usize = 4000;

enum WriteJob {
    Layouts(std::path::PathBuf, HashMap<String, FolderLayout>),
    Columns(std::path::PathBuf, HashMap<String, crate::settings::ColumnPrefs>),
    FolderDefaults(std::path::PathBuf, HashMap<String, FolderDefault>),
    Folds(std::path::PathBuf, HashMap<String, FoldedGroups>),
}

fn write_job(job: WriteJob) -> Result<(), String> {
    let (path, text) = match job {
        WriteJob::Layouts(path, map) => (path, serde_json::to_vec(&map)),
        WriteJob::Columns(path, map) => (path, serde_json::to_vec(&map)),
        WriteJob::FolderDefaults(path, map) => (path, serde_json::to_vec(&map)),
        WriteJob::Folds(path, map) => (path, serde_json::to_vec(&map)),
    };
    let text = text.map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_jobs(rx: mpsc::Receiver<WriteJob>) {
    for job in rx {
        if let Err(e) = write_job(job) {
            log::error!("layout: could not write: {e}");
        }
    }
}

fn write_later(job: WriteJob) {
    static WRITER: OnceLock<mpsc::Sender<WriteJob>> = OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        if let Err(e) = std::thread::Builder::new().name("rf-layout-writer".into()).spawn(move || write_jobs(rx)) {
            log::error!("layout: could not start writer: {e}");
        }
        tx
    });
    if let Err(e) = writer.send(job) {
        log::error!("layout: could not queue write: {e}");
    }
}

fn file() -> Option<std::path::PathBuf> {
    crate::settings::app_dir().map(|d| d.join("layouts.json"))
}

fn key(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

/// What the app remembers of a folder's look (its layout, columns, default for its subfolders and folded groups) goes along when it is
/// renamed or moved, with that of the folders inside it. `pairs` are the (old, new) paths of one command.
pub fn follow(cx: &mut App, pairs: &[(std::path::PathBuf, std::path::PathBuf)]) {
    let pairs: HashMap<String, String> = pairs.iter().map(|(from, to)| (key(from), key(to))).filter(|(from, to)| from != to).collect();
    if pairs.is_empty() {
        return;
    }
    if rekey(&mut store(cx).map, &pairs) {
        write_soon(cx);
    }
    if rekey(&mut columns_store(cx).map, &pairs) {
        write_columns_later(cx);
    }
    if rekey(&mut defaults_store(cx).map, &pairs) {
        write_defaults_later(cx);
    }
    if rekey(&mut folds_store(cx).map, &pairs) {
        write_folds_later(cx);
    }
}

/// Gives the entries at and under the old keys of `pairs` their new ones, all at once: folders of a batch may take each other's names.
/// Whether there were any.
fn rekey<V>(map: &mut HashMap<String, V>, pairs: &HashMap<String, String>) -> bool {
    let new_key = |k: &str| {
        let mut at = k;
        loop {
            if let Some(to) = pairs.get(at) {
                return Some(format!("{to}{}", &k[at.len()..]));
            }
            at = parent_key(at)?;
        }
    };
    let moves: Vec<(String, String)> = map.keys().filter_map(|k| Some((k.clone(), new_key(k)?))).collect();
    let moved: Vec<(String, V)> = moves.into_iter().filter_map(|(old, new)| Some((new, map.remove(&old)?))).collect();
    let any = !moved.is_empty();
    map.extend(moved);
    any
}

fn store(cx: &mut App) -> &mut Layouts {
    if !cx.has_global::<Layouts>() {
        cx.set_global(Layouts::default());
    }
    let l = cx.global_mut::<Layouts>();
    if !l.loaded {
        l.loaded = true;
        if let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) {
            l.map = serde_json::from_str(&text).unwrap_or_default();
        }
    }
    l
}

pub fn get(path: &Path, cx: &mut App) -> Option<FolderLayout> {
    store(cx).map.get(&key(path)).cloned()
}

pub fn pinned(path: &Path, cx: &mut App) -> Option<FolderLayout> {
    get(path, cx).filter(|l| l.pinned)
}

pub fn is_pinned(path: &Path, cx: &mut App) -> bool {
    pinned(path, cx).is_some()
}

/// Drops half the remembered layouts when the map hits `MAX`, preferring unpinned entries so
/// user-pinned folder overrides survive eviction.
fn evict_half(map: &mut HashMap<String, FolderLayout>) {
    let mut drop: Vec<String> = map.iter().filter(|(_, v)| !v.pinned).map(|(k, _)| k.clone()).take(MAX / 2).collect();
    if drop.len() < MAX / 2 {
        let need = MAX / 2 - drop.len();
        drop.extend(map.iter().filter(|(_, v)| v.pinned).map(|(k, _)| k.clone()).take(need));
    }
    for k in drop {
        map.remove(&k);
    }
}

pub fn set(path: &Path, layout: FolderLayout, cx: &mut App) {
    let s = store(cx);
    if s.map.get(&key(path)) == Some(&layout) {
        return;
    }
    if s.map.len() >= MAX {
        evict_half(&mut s.map);
    }
    s.map.insert(key(path), layout);
    write_soon(cx);
}

/// Puts the folder order of Settings into every remembered layout (issue 2949: the Folders
/// first switch changed nothing in a folder that had been shown before, because its remembered
/// layout still held the old order, and a restart read that back). A folder order chosen in a
/// folder after the switch was flipped is kept as before: it stands until the switch moves again.
/// `up` and `down`: (folders first, files first) for a list in ascending and in descending order (issue 5179).
pub fn set_order_everywhere(up: (bool, bool), down: (bool, bool), cx: &mut App) {
    if apply_order(&mut store(cx).map, up, down) {
        write_soon(cx);
    }
}

/// "Apply these to every folder now" (Settings › Layout and sorting, design 1.4.2): every folder's remembered layout is forgotten, so
/// each folder opens with the defaults of Settings again. WHY: a folder whose layout was changed once keeps it, and the defaults
/// then seemed to do nothing there (R2: issues 4053, 2949, 3302, 893, discussion 2421); nothing said so or let it go. The layouts
/// that are no folder's stay (the searches', the tags', and the one of "the same layout in all folders"), and so do the columns a
/// folder was given (`folder-columns.json`, issue 4053). Gives back how many were forgotten.
pub fn forget_folder_layouts(cx: &mut App) -> usize {
    let n = forget_folders(&mut store(cx).map);
    if n > 0 {
        write_soon(cx);
    }
    n
}

/// How many folders remember a layout of their own.
pub fn folder_layout_count(cx: &mut App) -> usize {
    store(cx).map.keys().filter(|k| is_folder_key(k)).count()
}

/// A key of a folder's layout: the others are names in `<…>`, which no path starts with (`<all folders>`, `<search results>`,
/// `<tag 3>`, folder_view.rs).
fn is_folder_key(k: &str) -> bool {
    !k.starts_with('<')
}

/// The folders' layouts out of `map`: how many went.
fn forget_folders(map: &mut HashMap<String, FolderLayout>) -> usize {
    let before = map.len();
    map.retain(|k, _| !is_folder_key(k));
    before - map.len()
}

/// The order into every layout of `map`: true when one of them changed.
fn apply_order(map: &mut HashMap<String, FolderLayout>, up: (bool, bool), down: (bool, bool)) -> bool {
    let mut changed = false;
    for l in map.values_mut() {
        let (dirs_first, files_first) = if l.desc { down } else { up };
        if (l.dirs_first, l.files_first) != (dirs_first, files_first) {
            l.dirs_first = dirs_first;
            l.files_first = files_first;
            changed = true;
        }
    }
    changed
}

/// Writes the layouts in the background, a burst of changes once.
fn write_soon(cx: &mut App) {
    let s = store(cx);
    s.dirty_gen += 1;
    let gen_ = s.dirty_gen;
    // coalesce bursts (sort clicks) into one write
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
        let _ = cx.update(|cx| {
            let s = store(cx);
            if s.dirty_gen != gen_ {
                return;
            }
            if let Some(f) = file() {
                write_later(WriteJob::Layouts(f, s.map.clone()));
            } else {
                log::error!("layout: no configuration directory");
            }
        });
    })
    .detach();
}

// ------------------------------------------------------------------ a folder's own Details columns

/// The Details columns a folder was given in it (Settings › Layout › "Use the same layout and sorting in all folders" off; issue 755:
/// "it doesn't matter whether I turn it ON or OFF, the layout still applies to all folders": the columns were one set for every
/// folder). In a file of their own, `folder-columns.json`, so `layouts.json` stays as older builds read it. A folder without an entry
/// shows the columns of Settings.
#[derive(Default)]
struct FolderColumns {
    map: HashMap<String, crate::settings::ColumnPrefs>,
    loaded: bool,
    dirty_gen: u64,
}
impl Global for FolderColumns {}

fn columns_file() -> Option<std::path::PathBuf> {
    crate::settings::app_dir().map(|d| d.join("folder-columns.json"))
}

fn columns_store(cx: &mut App) -> &mut FolderColumns {
    if !cx.has_global::<FolderColumns>() {
        cx.set_global(FolderColumns::default());
    }
    let c = cx.global_mut::<FolderColumns>();
    if !c.loaded {
        c.loaded = true;
        if let Some(text) = columns_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            c.map = serde_json::from_str(&text).unwrap_or_default();
        }
    }
    c
}

/// The columns `path` was given in it, if any.
pub fn columns(path: &Path, cx: &mut App) -> Option<crate::settings::ColumnPrefs> {
    columns_store(cx).map.get(&key(path)).cloned()
}

/// Keeps `cols` as `path`'s own columns (written in the background, a burst of changes once).
pub fn set_columns(path: &Path, cols: crate::settings::ColumnPrefs, cx: &mut App) {
    let s = columns_store(cx);
    if s.map.get(&key(path)) == Some(&cols) {
        return;
    }
    if s.map.len() >= MAX {
        let drop: Vec<String> = s.map.keys().take(MAX / 2).cloned().collect();
        for k in drop {
            s.map.remove(&k);
        }
    }
    s.map.insert(key(path), cols);
    write_columns_later(cx);
}

fn write_columns_later(cx: &mut App) {
    let s = columns_store(cx);
    s.dirty_gen += 1;
    let gen_ = s.dirty_gen;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
        let _ = cx.update(|cx| {
            let s = columns_store(cx);
            if s.dirty_gen != gen_ {
                return;
            }
            if let Some(f) = columns_file() {
                write_later(WriteJob::Columns(f, s.map.clone()));
            } else {
                log::error!("layout: no configuration directory");
            }
        });
    })
    .detach();
}

/// The default a folder hands down to the folders inside it: its layout and, when it has columns
/// of its own, those too (issue 3590: a folder such as Downloads should be able to lay out its own
/// subfolders without changing every folder on the computer, which is what `sync_layout` and
/// "make default for all folders" do). `columns` is `None` when the folder never set columns of its
/// own: a subfolder then keeps the columns it would otherwise get, from Settings. Kept in a file of
/// its own (`folder-defaults.json`), so `layouts.json` stays as older builds read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderDefault {
    pub layout: FolderLayout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<crate::settings::ColumnPrefs>,
}

/// Default per subtree, with the same cap as the remembered layouts above: a folder default is
/// set by hand and stays useful for the life of the machine, so the cap is a large one.
const MAX_DEFAULTS: usize = 2000;

#[derive(Default)]
struct FolderDefaults {
    map: HashMap<String, FolderDefault>,
    loaded: bool,
    dirty_gen: u64,
}
impl Global for FolderDefaults {}

fn defaults_file() -> Option<std::path::PathBuf> {
    crate::settings::app_dir().map(|d| d.join("folder-defaults.json"))
}

fn defaults_store(cx: &mut App) -> &mut FolderDefaults {
    if !cx.has_global::<FolderDefaults>() {
        cx.set_global(FolderDefaults::default());
    }
    let s = cx.global_mut::<FolderDefaults>();
    if !s.loaded {
        s.loaded = true;
        if let Some(text) = defaults_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            s.map = serde_json::from_str(&text).unwrap_or_default();
        }
    }
    s
}

/// Inserts `value` into `map` with the same eviction `set` and `set_columns` use (forget an
/// arbitrary half once the cap is reached; these are conveniences, not data). Returns whether
/// anything changed, so a repeated identical value does not queue a write.
fn put_capped<K, V: PartialEq>(map: &mut HashMap<K, V>, k: K, v: V, cap: usize) -> bool
where
    K: std::hash::Hash + Eq + Clone,
{
    if map.get(&k) == Some(&v) {
        return false;
    }
    if map.len() >= cap {
        let drop: Vec<K> = map.keys().take(cap / 2).cloned().collect();
        for dk in drop {
            map.remove(&dk);
        }
    }
    map.insert(k, v);
    true
}

fn write_defaults_later(cx: &mut App) {
    let s = defaults_store(cx);
    s.dirty_gen += 1;
    let gen_ = s.dirty_gen;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
        let _ = cx.update(|cx| {
            let s = defaults_store(cx);
            if s.dirty_gen != gen_ {
                return;
            }
            if let Some(f) = defaults_file() {
                write_later(WriteJob::FolderDefaults(f, s.map.clone()));
            } else {
                log::error!("layout: no configuration directory");
            }
        });
    })
    .detach();
}

/// Keeps `value` as the default `path` hands down (written in the background, a burst of changes once).
pub fn set_default(path: &Path, value: FolderDefault, cx: &mut App) {
    if put_capped(&mut defaults_store(cx).map, key(path), value, MAX_DEFAULTS) {
        write_defaults_later(cx);
    }
}

/// Drops the default `path` hands down, if there was one (written in the background).
pub fn remove_default(path: &Path, cx: &mut App) {
    if defaults_store(cx).map.remove(&key(path)).is_some() {
        write_defaults_later(cx);
    }
}

/// Layouts that stop this folder's default reaching its subfolders (issue 3590).
/// Leave the parent itself, pinned layouts and subtrees with a nearer default alone.
fn inherited_overrides<T>(map: &HashMap<String, T>, defaults: &HashMap<String, FolderDefault>, root: &str, pinned: impl Fn(&T) -> bool) -> Vec<String> {
    if !defaults.contains_key(root) {
        return Vec::new();
    }
    map.iter().filter_map(|(k, l)| {
        if k == root || pinned(l) || !is_folder_key(k) {
            return None;
        }
        let mut at = k.as_str();
        loop {
            if defaults.contains_key(at) {
                return (at == root).then(|| k.clone());
            }
            at = parent_key(at)?;
        }
    }).collect()
}

fn clear_inherited_overrides(map: &mut HashMap<String, FolderLayout>, defaults: &HashMap<String, FolderDefault>, root: &str) -> usize {
    let keys = inherited_overrides(map, defaults, root, |l| l.pinned);
    for k in &keys {
        map.remove(k);
    }
    keys.len()
}

/// How many remembered layouts prevent the default from applying.
pub fn subfolder_override_count(path: &Path, cx: &mut App) -> usize {
    let defaults = defaults_store(cx).map.clone();
    inherited_overrides(&store(cx).map, &defaults, &key(path), |l| l.pinned).len()
}

/// Use the existing default in already visited subfolders too, without opening them or changing their files.
pub fn forget_subfolder_overrides(path: &Path, cx: &mut App) -> usize {
    let defaults = defaults_store(cx).map.clone();
    let n = clear_inherited_overrides(&mut store(cx).map, &defaults, &key(path));
    if n > 0 {
        write_soon(cx);
    }
    n
}

/// The default `path` itself hands down, if any.
pub fn own_default(path: &Path, cx: &mut App) -> Option<FolderDefault> {
    defaults_store(cx).map.get(&key(path)).cloned()
}

/// The nearest default covering `path`: `path`'s own first, then each ancestor up to the drive
/// root, the map consulted at every step (issue 3590). The key form `path`'s own `key` takes is
/// also returned, for the caller may need the folder that handed the default down. A folder
/// default covers only its own subtree: the walk never leaves the ancestors of `path`.
pub fn covering_default(path: &Path, cx: &mut App) -> Option<(String, FolderDefault)> {
    let s = defaults_store(cx);
    covering_in(&s.map, &key(path))
}

/// The nearest default in `map` covering `k`: `k` itself, then each parent of it (the key form
/// trims a trailing '\\' and lowercases, so a parent is the text before the last '\\').
fn covering_in(map: &HashMap<String, FolderDefault>, k: &str) -> Option<(String, FolderDefault)> {
    let mut cur = k;
    loop {
        if let Some(v) = map.get(cur) {
            return Some((cur.to_string(), v.clone()));
        }
        cur = parent_key(cur)?;
    }
}

/// The key of the folder that holds the one of `k`. A path of Linux or macOS is divided by slashes and ends at the root (`/`).
fn parent_key(k: &str) -> Option<&str> {
    if !k.starts_with('/') {
        return k.rfind('\\').filter(|&i| i > 0).map(|i| &k[..i]);
    }
    let i = k.rfind('/').filter(|_| k.len() > 1)?;
    Some(&k[..i.max(1)])
}

/// The columns of the nearest folder default above `path` that hands columns down, if any
/// (issue 3590): a nearer default without columns of its own does not stop the walk, since it
/// never set any (the `columns` field is `None` exactly then).
pub fn covering_default_columns(path: &Path, cx: &mut App) -> Option<crate::settings::ColumnPrefs> {
    covering_columns_in(&defaults_store(cx).map, &key(path))
}

/// The columns of the nearest default in `map` above `k` that hands columns down: a nearer
/// default without columns of its own does not stop the walk (see `covering_default_columns`).
fn covering_columns_in(map: &HashMap<String, FolderDefault>, k: &str) -> Option<crate::settings::ColumnPrefs> {
    let mut cur = k;
    loop {
        cur = parent_key(cur)?;
        if let Some(c) = map.get(cur).and_then(|d| d.columns.as_ref()) {
            return Some(c.clone());
        }
    }
}

// ------------------------------------------------------------------ the groups folded in a folder

/// The groups folded in a folder, with the grouping they belong to (`GroupBy::index`): their names mean nothing under another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FoldedGroups {
    group: u8,
    labels: BTreeSet<String>,
}

/// Settings › "Remember collapsed groups" (issue 3909). In a file of their own, `folded-groups.json`, as the columns are, so
/// `layouts.json` stays as older builds read it.
#[derive(Default)]
struct Folds {
    map: HashMap<String, FoldedGroups>,
    loaded: bool,
    dirty_gen: u64,
}
impl Global for Folds {}

fn folds_file() -> Option<std::path::PathBuf> {
    crate::settings::app_dir().map(|d| d.join("folded-groups.json"))
}

fn folds_store(cx: &mut App) -> &mut Folds {
    if !cx.has_global::<Folds>() {
        cx.set_global(Folds::default());
    }
    let s = cx.global_mut::<Folds>();
    if !s.loaded {
        s.loaded = true;
        if let Some(text) = folds_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            s.map = serde_json::from_str(&text).unwrap_or_default();
        }
    }
    s
}

/// The groups kept folded in `path` under the grouping `group`; none when they were folded under another one.
pub fn folds(path: &Path, group: u8, cx: &mut App) -> HashSet<String> {
    folds_of(&folds_store(cx).map, path, group)
}

fn folds_of(map: &HashMap<String, FoldedGroups>, path: &Path, group: u8) -> HashSet<String> {
    map.get(&key(path)).filter(|f| f.group == group).map(|f| f.labels.iter().cloned().collect()).unwrap_or_default()
}

/// Keeps the groups folded in `path` (written in the background, a burst of changes once). A folder with every group open has no
/// entry.
pub fn set_folds(path: &Path, group: u8, folded: &HashSet<String>, cx: &mut App) {
    let s = folds_store(cx);
    if put_folds(&mut s.map, path, group, folded) {
        write_folds_later(cx);
    }
}

fn write_folds_later(cx: &mut App) {
    let s = folds_store(cx);
    s.dirty_gen += 1;
    let gen_ = s.dirty_gen;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
        let _ = cx.update(|cx| {
            let s = folds_store(cx);
            if s.dirty_gen != gen_ {
                return;
            }
            if let Some(f) = folds_file() {
                write_later(WriteJob::Folds(f, s.map.clone()));
            } else {
                log::error!("layout: no configuration directory");
            }
        });
    })
    .detach();
}

/// The folds of `path` into `map`: true when that changed something.
fn put_folds(map: &mut HashMap<String, FoldedGroups>, path: &Path, group: u8, folded: &HashSet<String>) -> bool {
    let k = key(path);
    if folded.is_empty() {
        return map.remove(&k).is_some();
    }
    let new = FoldedGroups { group, labels: folded.iter().cloned().collect() };
    if map.get(&k) == Some(&new) {
        return false;
    }
    if map.len() >= MAX && !map.contains_key(&k) {
        let drop: Vec<String> = map.keys().take(MAX / 2).cloned().collect();
        for k in drop {
            map.remove(&k);
        }
    }
    map.insert(k, new);
    true
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::path::Path;

    use rf_core::SortKey;
    use serde::Deserialize;

    // (not `use super::*`: that brings gpui's `test` attribute macro into scope and #[test] then loops)
    use super::{FolderDefault, FolderLayout, MAX, WriteJob, apply_order, covering_columns_in, covering_in, default_grid, default_row, evict_half, folds_of, forget_folders, clear_inherited_overrides, inherited_overrides, put_capped, put_folds, rekey, write_job, write_jobs};

    fn layout(sort: SortKey) -> FolderLayout {
        FolderLayout { view: 0, sort, desc: true, dirs_first: true, files_first: false, row_size: 1, grid_size: 2, group: 0, then: rf_core::SortThen::NONE, sort_property: None, group_property: None, photo_group_off: false, pinned: false }
    }

    #[test]
    fn folded_groups_come_back_from_the_file_under_their_own_grouping_only() {
        let folded: HashSet<String> = ["Last week", "Older"].map(String::from).into();
        let dir = Path::new(r"C:\Users\a\Downloads");
        let mut map = HashMap::new();
        assert!(put_folds(&mut map, dir, 3, &folded));
        assert!(!put_folds(&mut map, dir, 3, &folded), "nothing new: nothing to write");
        let mut map: HashMap<_, _> = serde_json::from_str(&serde_json::to_string(&map).unwrap()).unwrap();
        assert_eq!(folds_of(&map, Path::new(r"c:\users\A\downloads\"), 3), folded, "the same folder, however it is written");
        assert!(folds_of(&map, dir, 2).is_empty(), "grouped by something else now");
        assert!(folds_of(&map, Path::new(r"C:\Users\a"), 3).is_empty(), "another folder");
        // all of them opened again: nothing is kept
        assert!(put_folds(&mut map, dir, 3, &HashSet::new()));
        assert!(map.is_empty());
    }

    #[test]
    fn grouping_off_in_photos_survives_a_round_trip_and_old_files_read_as_on() {
        // issue 3848: the choice is in the file, and a file from before it has no such key
        let mut l = layout(SortKey::Name);
        l.photo_group_off = true;
        let text = serde_json::to_string(&l).unwrap();
        assert!(text.contains("photo_group_off"), "{text}");
        assert_eq!(serde_json::from_str::<FolderLayout>(&text).unwrap(), l);
        let old = r#"{"view":5,"sort":"Name","desc":true,"dirs_first":true,"group":0}"#;
        assert!(!serde_json::from_str::<FolderLayout>(old).unwrap().photo_group_off);
        let plain = serde_json::to_string(&layout(SortKey::Name)).unwrap();
        assert!(!plain.contains("photo_group_off"), "{plain}");
    }

    #[test]
    fn the_settings_order_reaches_every_remembered_layout() {
        let mut map = HashMap::from([("c:\\a".to_string(), layout(SortKey::Name)), ("c:\\b".to_string(), FolderLayout { dirs_first: false, files_first: true, ..layout(SortKey::Size) })]);
        assert!(apply_order(&mut map, (false, false), (false, false)), "one layout held another order");
        assert!(map.values().all(|l| !l.dirs_first && !l.files_first), "both layouts took the mixed order");
        assert_eq!(map["c:\\b"].sort, SortKey::Size, "the rest of a layout is left as it was");
        assert!(!apply_order(&mut map, (false, false), (false, false)), "the same order again changes nothing");
        map.get_mut("c:\\a").unwrap().desc = false;
        apply_order(&mut map, (true, false), (false, true));
        assert!(map["c:\\a"].dirs_first && map["c:\\b"].files_first, "each by its own direction (issue 5179)");
    }

    #[test]
    fn applying_the_defaults_forgets_the_folders_layouts_only() {
        let mut map = HashMap::from([
            ("c:\\a".to_string(), layout(SortKey::Name)),
            ("\\\\server\\share".to_string(), layout(SortKey::Size)),
            ("<all folders>".to_string(), layout(SortKey::Modified)),
            ("<search results>".to_string(), layout(SortKey::Modified)),
            ("<tag 3>".to_string(), layout(SortKey::Type)),
        ]);
        assert_eq!(forget_folders(&mut map), 2, "the two folders forget theirs");
        let mut left: Vec<&str> = map.keys().map(String::as_str).collect();
        left.sort();
        assert_eq!(left, ["<all folders>", "<search results>", "<tag 3>"], "the layouts that are no folder's stay");
        assert_eq!(forget_folders(&mut map), 0);
    }

    #[test]
    fn resetting_subfolders_keeps_the_year_and_other_subtrees() {
        let root = r"c:\example\2026";
        let nested = r"c:\example\2026\nested";
        let other_year = r"c:\example\2025\batch";
        let similar = r"c:\example\20260\batch";
        let child = r"c:\example\2026\batch";
        let raw = r"c:\example\2026\batch\raw";
        let pinned = r"c:\example\2026\pinned";
        let nested_raw = r"c:\example\2026\nested\raw";
        let def = FolderDefault { layout: FolderLayout { view: 1, desc: false, ..layout(SortKey::Type) }, columns: None };
        let defaults = HashMap::from([(root.to_string(), def.clone()), (nested.to_string(), FolderDefault { layout: layout(SortKey::Modified), columns: None })]);
        let mut saved: HashMap<_, _> = [root, child, raw, other_year, similar, nested, nested_raw, "<all folders>", "<search results>"]
            .into_iter().map(|k| (k.to_string(), layout(SortKey::Name))).collect();
        saved.insert(pinned.to_string(), FolderLayout { pinned: true, ..layout(SortKey::Size) });
        assert_eq!(inherited_overrides(&saved, &defaults, root, |l| l.pinned).len(), 2);
        assert_eq!(clear_inherited_overrides(&mut saved, &defaults, root), 2);
        assert_eq!(saved[root].view, 0, "the year stays a list");
        for k in [other_year, similar, nested, nested_raw, pinned, "<all folders>", "<search results>"] {
            assert!(saved.contains_key(k), "{k} is outside this reset");
        }
        for k in [child, raw, r"c:\example\2026\other batch\raw"] {
            assert!(!saved.contains_key(k));
            let inherited = covering_in(&defaults, k).unwrap().1.layout;
            assert_eq!((inherited.view, inherited.sort, inherited.desc), (1, SortKey::Type, false));
        }
        assert_eq!(clear_inherited_overrides(&mut saved, &defaults, root), 0);
        // A later manual override is still local to one folder.
        saved.insert(child.to_string(), layout(SortKey::Modified));
        assert_eq!(saved[child].sort, SortKey::Modified);
        assert_eq!(covering_in(&defaults, raw).unwrap().1.layout.sort, SortKey::Type);
        let saved: HashMap<String, FolderLayout> = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(saved[root].view, 0);
        assert!(!saved.contains_key(raw));
    }

    #[test]
    fn resetting_without_a_default_does_nothing_and_linux_uses_whole_folders() {
        let root = "/photos/2026";
        let mut saved = HashMap::from([
            (root.to_string(), layout(SortKey::Name)),
            ("/photos/2026/raw".to_string(), layout(SortKey::Name)),
            ("/photos/20260/raw".to_string(), layout(SortKey::Name)),
        ]);
        assert_eq!(clear_inherited_overrides(&mut saved, &HashMap::new(), root), 0);
        let defaults = HashMap::from([(root.to_string(), FolderDefault { layout: layout(SortKey::Type), columns: None })]);
        assert_eq!(clear_inherited_overrides(&mut saved, &defaults, root), 1);
        assert_eq!(saved.len(), 2);
        assert!(saved.contains_key(root));
        assert!(saved.contains_key("/photos/20260/raw"));
    }

    #[test]
    fn layout_writer_keeps_the_last_queued_snapshot() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("rustyfiles-layout-writer-{}-{stamp}", std::process::id()));
        let file = dir.join("layouts.json");
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || write_jobs(rx));
        for sort in [SortKey::Name, SortKey::Modified, SortKey::Size] {
            tx.send(WriteJob::Layouts(file.clone(), HashMap::from([("c:\\a".into(), layout(sort))]))).unwrap();
        }
        drop(tx);
        worker.join().unwrap();
        let saved: HashMap<String, FolderLayout> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["c:\\a"].sort, SortKey::Size);
        assert!(write_job(WriteJob::Layouts(file.join("invalid.json"), HashMap::new())).is_err());
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    /// What an older build's layout looked like: five sort keys, no `sort_x`, unknown fields ignored.
    #[derive(Deserialize, Debug, PartialEq)]
    enum OldKey {
        Name,
        Modified,
        Created,
        Size,
        Type,
    }
    #[derive(Deserialize, Debug)]
    #[allow(dead_code)]
    struct OldLayout {
        view: u8,
        sort: OldKey,
        desc: bool,
        dirs_first: bool,
        #[serde(default)]
        files_first: bool,
        #[serde(default = "default_row")]
        row_size: u8,
        #[serde(default = "default_grid")]
        grid_size: u8,
        group: u8,
    }

    #[test]
    fn a_layout_file_written_before_the_new_keys_still_loads() {
        let old = r#"{"c:\\a":{"view":0,"sort":"Size","desc":true,"dirs_first":true,"group":3},
                      "c:\\b":{"view":1,"sort":"Type","desc":false,"dirs_first":false,"files_first":true,"row_size":2,"grid_size":3,"group":0}}"#;
        let map: HashMap<String, FolderLayout> = serde_json::from_str(old).expect("old file parses");
        assert_eq!(map["c:\\a"].sort, SortKey::Size);
        assert_eq!(map["c:\\a"].row_size, 1, "fields missing in the old file take their defaults");
        assert!(map["c:\\b"].files_first);
        assert_eq!(map["c:\\b"].sort, SortKey::Type);
    }

    #[test]
    fn a_new_key_survives_a_round_trip() {
        for k in [SortKey::Tag, SortKey::Path, SortKey::Sync, SortKey::Modified] {
            let text = serde_json::to_string(&layout(k)).unwrap();
            let back: FolderLayout = serde_json::from_str(&text).unwrap();
            assert_eq!(back, layout(k), "{text}");
        }
    }

    #[test]
    fn a_new_key_is_written_as_name_so_that_an_older_build_reads_the_file() {
        let mut map = HashMap::new();
        map.insert("c:\\t".to_string(), layout(SortKey::Tag));
        map.insert("c:\\s".to_string(), layout(SortKey::Size));
        let text = serde_json::to_string(&map).unwrap();
        assert!(text.contains(r#""sort_x":"tag""#), "{text}");
        // an older build: every folder's layout reads, the new key's folder sorts by name
        let old: HashMap<String, OldLayout> = serde_json::from_str(&text).expect("an older build parses the file");
        assert_eq!(old["c:\\t"].sort, OldKey::Name);
        assert!(old["c:\\t"].desc);
        assert_eq!(old["c:\\s"].sort, OldKey::Size);
        // and the file of an older key carries no new field at all
        assert!(!serde_json::to_string(&layout(SortKey::Size)).unwrap().contains("sort_x"));
    }

    #[test]
    fn the_keys_after_the_first_are_kept_per_folder_and_an_old_file_has_none() {
        use rf_core::{SortDir, SortThen};
        let then = SortThen::from_list(SortKey::Name, &[(SortKey::Size, SortDir::Desc), (SortKey::Type, SortDir::Asc)]);
        let with = FolderLayout { then, ..layout(SortKey::Name) };
        let text = serde_json::to_string(&with).unwrap();
        let back: FolderLayout = serde_json::from_str(&text).unwrap();
        assert_eq!(back.then.to_list(), vec![(SortKey::Size, SortDir::Desc), (SortKey::Type, SortDir::Asc)]);
        // an older build ignores the field and sorts by the first key alone
        let old: OldLayout = serde_json::from_str(&text).expect("an older build parses it");
        assert_eq!(old.sort, OldKey::Name);
        // no chain: nothing is written, and a file without the field reads as none
        assert!(!serde_json::to_string(&layout(SortKey::Size)).unwrap().contains("then"));
        let old_file = r#"{"view":0,"sort":"Size","desc":true,"dirs_first":true,"group":0}"#;
        assert!(serde_json::from_str::<FolderLayout>(old_file).unwrap().then.is_empty());
        // a key that cannot follow, or repeats the first, is dropped on reading
        let odd = r#"{"view":0,"sort":"Size","desc":true,"dirs_first":true,"group":0,"then":[["Size","Asc"],["Tag","Asc"],["Name","Desc"]]}"#;
        assert_eq!(serde_json::from_str::<FolderLayout>(odd).unwrap().then.to_list(), vec![(SortKey::Name, SortDir::Desc)]);
    }

    #[test]
    fn a_key_name_from_a_later_build_leaves_the_key_an_older_build_would_read() {
        let text = r#"{"view":0,"sort":"Modified","sort_x":"owner","desc":false,"dirs_first":true,"group":0}"#;
        let l: FolderLayout = serde_json::from_str(text).unwrap();
        assert_eq!(l.sort, SortKey::Modified);
    }

    #[test]
    fn a_folder_default_covers_its_subtree_on_linux() {
        let default = |sort| FolderDefault { layout: layout(sort), columns: Some(crate::settings::ColumnPrefs::default()) };
        let mut map = HashMap::from([("/home/me/photos".to_string(), default(SortKey::Size))]);
        let from = |map: &HashMap<String, FolderDefault>, k: &str| covering_in(map, k).map(|(k, _)| k);
        assert_eq!(from(&map, "/home/me/photos/2026/may").as_deref(), Some("/home/me/photos"));
        assert_eq!((from(&map, "/home/me/photos 2"), from(&map, "/home/me"), from(&map, "/")), (None, None, None));
        assert!(covering_columns_in(&map, "/home/me/photos/2026").is_some());
        assert!(covering_columns_in(&map, "/home/me/photos").is_none());
        // the root covers everything that has no nearer one
        map.insert("/".to_string(), default(SortKey::Name));
        assert_eq!(from(&map, "/etc").as_deref(), Some("/"));
        assert_eq!(from(&map, "/home/me/photos/2026").as_deref(), Some("/home/me/photos"));
    }

    #[test]
    fn a_folder_default_covers_its_subtree_and_only_its_subtree() {
        // (issue 3590) the nearest default covering a folder: its own first, then each ancestor
        let dl = FolderDefault { layout: layout(SortKey::Size), columns: None };
        let mut map = HashMap::from([("c:\\users\\noah\\downloads".to_string(), dl.clone())]);
        assert_eq!(covering_in(&map, "c:\\users\\noah\\downloads").map(|(k, _)| k).as_deref(), Some("c:\\users\\noah\\downloads"), "a folder's own default covers itself");
        assert_eq!(covering_in(&map, "c:\\users\\noah\\downloads\\media\\2026").map(|(k, _)| k).as_deref(), Some("c:\\users\\noah\\downloads"), "a subfolder is covered by the nearest ancestor above it");
        assert_eq!(covering_in(&map, "c:\\users\\noah\\documents"), None, "a folder outside the subtree is not covered");
        assert_eq!(covering_in(&map, "c:\\users\\noah\\download"), None, "a name that merely starts alike is not inside the subtree");
        assert_eq!(covering_in(&map, "c:\\"), None, "the drive root is not inside any folder's subtree");
        assert_eq!(covering_in(&map, ""), None, "an empty key has no ancestors");
        // a nearer ancestor's default wins over a farther one's
        map.insert("c:\\users\\noah".to_string(), FolderDefault { layout: layout(SortKey::Name), columns: None });
        assert_eq!(covering_in(&map, "c:\\users\\noah\\downloads\\media").unwrap().1.layout.sort, SortKey::Size, "the nearest ancestor's default is the one that applies");
        assert_eq!(covering_in(&map, "c:\\users\\noah\\documents").map(|(k, _)| k).as_deref(), Some("c:\\users\\noah"), "a folder with no nearer default takes the next one up");
    }

    #[test]
    fn a_folder_default_round_trips_and_an_old_file_has_no_default() {
        let with_cols = FolderDefault { layout: layout(SortKey::Modified), columns: Some(crate::settings::ColumnPrefs::default()) };
        let text = serde_json::to_string(&with_cols).unwrap();
        assert_eq!(serde_json::from_str::<FolderDefault>(&text).unwrap(), with_cols);
        let without = FolderDefault { layout: layout(SortKey::Size), columns: None };
        let text = serde_json::to_string(&without).unwrap();
        assert!(!text.contains("columns"), "columns the folder never set are not written: {text}");
        assert_eq!(serde_json::from_str::<FolderDefault>(&text).unwrap(), without, "a file without columns reads as none");
        // and the whole map, as it sits in folder-defaults.json
        let map: HashMap<String, FolderDefault> = HashMap::from([("c:\\a".to_string(), without.clone())]);
        let text = serde_json::to_string(&map).unwrap();
        assert_eq!(serde_json::from_str::<HashMap<String, FolderDefault>>(&text).unwrap(), map);
    }

    #[test]
    fn a_folder_default_without_columns_of_its_own_leaves_the_walk_running() {
        // (issue 3590) columns come from the nearest default above that hands columns down; a
        // nearer default that never set columns does not stop the walk
        let cols = crate::settings::ColumnPrefs { modified: false, ..Default::default() };
        let mut map = HashMap::from([
            ("c:\\a".to_string(), FolderDefault { layout: layout(SortKey::Name), columns: Some(cols.clone()) }),
            ("c:\\a\\b".to_string(), FolderDefault { layout: layout(SortKey::Size), columns: None }),
        ]);
        assert_eq!(covering_columns_in(&map, "c:\\a\\b\\c"), Some(cols.clone()), "a default without columns of its own hands nothing down, so the walk reaches the one above it");
        assert_eq!(covering_columns_in(&map, "c:\\a\\b"), Some(cols.clone()), "the folder's own default without columns leaves its own columns to the one above");
        assert_eq!(covering_columns_in(&map, "c:\\a"), None, "a folder's own default is not above itself");
        assert_eq!(covering_columns_in(&map, "c:\\x"), None, "no default above, no columns");
        map.insert("c:\\a\\b".to_string(), FolderDefault { layout: layout(SortKey::Size), columns: Some(crate::settings::ColumnPrefs { size: false, ..Default::default() }) });
        assert_eq!(covering_columns_in(&map, "c:\\a\\b\\c").map(|c| c.size), Some(false), "a nearer default with columns of its own is the one that hands them down");
    }

    #[test]
    fn a_full_default_map_forgets_half_and_the_same_value_changes_nothing() {
        let mut map: HashMap<String, FolderDefault> = HashMap::new();
        let d = FolderDefault { layout: layout(SortKey::Name), columns: None };
        assert!(put_capped(&mut map, "c:\\a".to_string(), d.clone(), 4));
        assert!(!put_capped(&mut map, "c:\\a".to_string(), d.clone(), 4), "the same value again changes nothing");
        for n in 0..4 {
            put_capped(&mut map, format!("c:\\{n}"), d.clone(), 4);
        }
        assert!(map.len() <= 4, "the cap holds: {} entries", map.len());
    }

    #[test]
    fn property_sort_and_group_survive_a_round_trip_and_old_readers() {
        let mut l = layout(SortKey::Modified);
        l.sort_property = Some("System.Photo.DateTaken".into());
        l.group_property = Some("System.Music.AlbumTitle".into());
        let text = serde_json::to_string(&l).unwrap();
        assert_eq!(serde_json::from_str::<FolderLayout>(&text).unwrap(), l);
        let old: OldLayout = serde_json::from_str(&text).unwrap();
        assert_eq!(old.sort, OldKey::Modified);
        let old_file = r#"{"view":0,"sort":"Size","desc":true,"dirs_first":true,"group":0}"#;
        let old: FolderLayout = serde_json::from_str(old_file).unwrap();
        assert_eq!(old.sort_property, None);
        assert_eq!(old.group_property, None);
    }

    #[test]
    fn pinned_layout_round_trips_and_omits_when_false() {
        let mut l = layout(SortKey::Modified);
        l.group = 3;
        let plain = serde_json::to_string(&l).unwrap();
        assert!(!plain.contains("pinned"), "{plain}");
        assert!(!serde_json::from_str::<FolderLayout>(&plain).unwrap().pinned);

        l.pinned = true;
        let text = serde_json::to_string(&l).unwrap();
        assert!(text.contains(r#""pinned":true"#), "{text}");
        let back: FolderLayout = serde_json::from_str(&text).unwrap();
        assert_eq!(back, l);
    }

    #[test]
    fn what_is_remembered_of_a_folder_follows_its_new_name() {
        let map = |list: &[(&str, u8)]| list.iter().map(|(k, v)| (k.to_string(), *v)).collect::<HashMap<String, u8>>();
        let pairs = |list: &[(&str, &str)]| list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<HashMap<String, String>>();
        let mut m = map(&[(r"c:\a", 1), (r"c:\a\in", 2), (r"c:\ab", 3), (r"c:\b", 4), (r"c:\new", 9)]);
        assert!(rekey(&mut m, &pairs(&[(r"c:\a", r"c:\new")])));
        assert_eq!(m, map(&[(r"c:\new", 1), (r"c:\new\in", 2), (r"c:\ab", 3), (r"c:\b", 4)]), "what an earlier folder of that name left goes");
        // two that swap their names
        assert!(rekey(&mut m, &pairs(&[(r"c:\new", r"c:\b"), (r"c:\b", r"c:\new")])));
        assert_eq!(m, map(&[(r"c:\b", 1), (r"c:\b\in", 2), (r"c:\ab", 3), (r"c:\new", 4)]));
        assert!(!rekey(&mut m, &pairs(&[(r"c:\x", r"c:\y")])), "nothing is remembered of it");
        let mut linux = map(&[("/home/a", 1), ("/home/a/in", 2)]);
        assert!(rekey(&mut linux, &pairs(&[("/home/a", "/home/b")])));
        assert_eq!(linux, map(&[("/home/b", 1), ("/home/b/in", 2)]));
    }

    #[test]
    fn eviction_prefers_unpinned_layouts() {
        let mut map = HashMap::new();
        let mut pinned = layout(SortKey::Modified);
        pinned.pinned = true;
        map.insert("c:\\users\\me\\downloads".to_string(), pinned);
        for i in 0..MAX {
            map.insert(format!("c:\\tmp\\f{i}"), layout(SortKey::Name));
        }
        evict_half(&mut map);
        assert!(map.contains_key("c:\\users\\me\\downloads"), "pinned folder must survive eviction");
        assert!(map["c:\\users\\me\\downloads"].pinned);
        assert_eq!(map.len(), MAX + 1 - MAX / 2);
    }
}
