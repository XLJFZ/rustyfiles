//! Tags as a GPUI global, persisted to %APPDATA%\rustyfiles\tags.json.

use std::path::{Path, PathBuf};

use gpui::*;
use rf_core::tags::TagStore;

use crate::t;

pub struct Tags(pub TagStore);
impl Global for Tags {}

fn path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("tags.json"))
}

pub fn load() -> Tags {
    Tags(path().map(|p| TagStore::load(&p)).unwrap_or_default())
}

/// The tagged paths at or under `roots`: what a move of them has to carry along (asked before the move starts).
pub fn under(cx: &App, roots: &[PathBuf]) -> Vec<PathBuf> {
    cx.try_global::<Tags>().map(|t| t.0.under(roots)).unwrap_or_default()
}

/// Tags go where a finished move took their items (`moves` from `rf_core::tags::moved_to`).
/// The deepest first: a folder's move carries what is tagged inside it, so an item with a
/// place of its own in the list (a "keep both" name) must land before its folder is read.
pub fn follow(cx: &mut App, moves: &[(PathBuf, PathBuf)]) {
    if !moves.is_empty() {
        let mut moves: Vec<&(PathBuf, PathBuf)> = moves.iter().collect();
        moves.sort_by_key(|(from, _)| std::cmp::Reverse(from.components().count()));
        update(cx, |t| moves.iter().for_each(|(from, to)| t.moved(from, to)));
    }
}

/// Tags follow the items of a rename, one or a whole batch; nothing is written when none of them has a tag.
pub fn renamed(cx: &mut App, pairs: &[(PathBuf, PathBuf)]) {
    if cx.try_global::<Tags>().is_some_and(|t| pairs.iter().any(|(from, _)| t.0.holds(from))) {
        update(cx, |t| t.moved_together(pairs));
    }
}

pub fn update(cx: &mut App, f: impl FnOnce(&mut TagStore)) {
    static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    cx.update_global::<Tags, _>(|t, _| f(&mut t.0));
    let snapshot = cx.global::<Tags>().0.clone();
    let seq = GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        if GEN.load(std::sync::atomic::Ordering::SeqCst) != seq {
            return;
        }
        if let Some(p) = path() {
            if let Err(e) = snapshot.save_if(&p, || GEN.load(std::sync::atomic::Ordering::SeqCst) == seq) {
                log::warn!("tags save: {e}");
            }
        }
    });
    cx.refresh_windows();
}

/// After a deletion of ours: the deleted items that carried a tag (or held tagged items) are looked at on the disk, off this thread,
/// and the ones that are really gone leave the tags. Home counted them still, and the tag's list showed them (issue 1722). A drive
/// pulled out meanwhile says nothing about them: they stay.
pub fn forget_deleted(cx: &mut App, paths: Vec<PathBuf>) {
    let store = &cx.global::<Tags>().0;
    let tagged: Vec<PathBuf> = paths.into_iter().filter(|p| store.holds(p)).collect();
    if tagged.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        let gone: Vec<PathBuf> =
            cx.background_spawn(async move { tagged.into_iter().filter(|p| missing(p) && root_of(p).exists()).collect() }).await;
        if !gone.is_empty() {
            let _ = cx.update(|cx| update(cx, |t| t.forget(&gone)));
        }
    })
    .detach();
}

/// Tagged items that are gone from the disk leave the tags, once, a while after the file manager starts, off the interface thread.
/// Issue 1722: items deleted outside rustyfiles, or before 1.2.0, stayed in the tags and Home kept counting them. Only an item that is
/// certainly deleted goes ([`is_gone`]): a tag that stays for nothing is a row too many, one that is lost cannot be found again.
pub fn prune_gone(cx: &mut App) {
    let paths = cx.global::<Tags>().0.all_paths();
    if paths.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(20)).await;
        let gone: Vec<PathBuf> = cx
            .background_spawn(async move {
                let (clouds, mut disks) = (cloud_folders(), std::collections::HashMap::new());
                paths.into_iter().filter(|p| is_gone(p, &clouds, |p| *disks.entry(root_of(p)).or_insert_with(|| disk_of(p)))).collect()
            })
            .await;
        if !gone.is_empty() {
            log::info!("tags: {} tagged item(s) no longer on the disk were forgotten", gone.len());
            let _ = cx.update(|cx| update(cx, |t| t.forget(&gone)));
        }
    })
    .detach();
}

/// What a tagged path is on, as far as its absence says something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Disk {
    /// The disk the system runs from: always the same one.
    System,
    /// Another disk inside the computer.
    Inside,
    /// Everything that comes and goes, or did not say what it is: a stick, a card, a USB disk, a share, a mounted image.
    Other,
}

/// The drive of `p`: `D:\`.
fn root_of(p: &Path) -> PathBuf {
    p.components().take(2).collect()
}

/// What the disk says about `p` as its name is written: without the `\\?\` form Windows drops a dot or a space at the end of a name, and
/// the folder "Studio Inc." is looked for as "Studio Inc".
fn look(p: &Path) -> std::io::Result<std::fs::Metadata> {
    // (that form does not know the `.` and the doubled separators `components` leaves out)
    #[cfg(windows)]
    let p = &{
        use std::os::windows::ffi::OsStringExt as _;
        let long = rf_win::wide::long_path(&p.components().collect::<PathBuf>());
        PathBuf::from(std::ffi::OsString::from_wide(&long[..long.len() - 1]))
    };
    std::fs::symlink_metadata(p)
}

/// Windows says that `p` is not there. Any other error (no answer, no access, a locked drive) says nothing about it.
fn missing(p: &Path) -> bool {
    look(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

#[cfg(windows)]
fn disk_of(p: &Path) -> Disk {
    use rf_win::drives::{Bus, disk_info, is_network_path, is_removable};
    // (a network path is not looked at: a share that is away can hold a call for seconds)
    if p.to_string_lossy().starts_with("\\\\") || is_network_path(p) || is_removable(p) {
        return Disk::Other;
    }
    let drive = root_of(p).to_string_lossy().trim_end_matches('\\').to_lowercase();
    if std::env::var("SystemDrive").is_ok_and(|s| s.to_lowercase() == drive) {
        return Disk::System;
    }
    match disk_info(p).bus {
        Some(Bus::Nvme | Bus::Sata | Bus::Raid | Bus::Spaces | Bus::Scsi) => Disk::Inside,
        _ => Disk::Other,
    }
}

#[cfg(not(windows))]
fn disk_of(p: &Path) -> Disk {
    // (without its disk a mount point is an empty folder of the system's own disk)
    let mounts = ["/media", "/run", "/mnt"].iter().any(|m| p.starts_with(m));
    if mounts || rf_win::drives::is_network_path(p) || rf_win::drives::is_removable(p) { Disk::Other } else { Disk::System }
}

/// The folders a cloud client fills. What is not there may be in the cloud still (signed out, not synced yet).
fn cloud_folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = crate::places::load_cloud_and_wsl().into_iter().map(|c| c.path).collect();
    // (the list has only the folders that are there now)
    out.extend(["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().filter_map(std::env::var_os).map(PathBuf::from));
    out.extend(dirs::home_dir().into_iter().flat_map(|h| ["iCloudDrive", "Dropbox"].map(|n| h.join(n))));
    out.retain(|p| !p.as_os_str().is_empty());
    out
}

/// Whether `p` is certainly deleted: missing from a disk that is certainly the one it was tagged on.
///
/// WHY: every item missing from a drive whose letter was there counted as deleted. With another stick under the same letter, 20
/// seconds were enough to lose all the tags of the first one, for good.
fn is_gone(p: &Path, clouds: &[PathBuf], disk: impl FnOnce(&Path) -> Disk) -> bool {
    let disk = disk(p);
    if disk == Disk::Other || !missing(p) {
        return false;
    }
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let own = lower(p);
    if clouds.iter().any(|c| own.starts_with(lower(c))) {
        return false;
    }
    let (root, mut kept) = (root_of(p), false);
    for folder in p.ancestors().skip(1).take_while(|f| f.starts_with(&root)) {
        match look(folder) {
            // a link or a mounted volume on the way: the item was on whatever that led to
            Ok(m) if m.is_symlink() => return false,
            Ok(_) => kept = kept || folder != root,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && folder != root => {}
            Err(_) => return false,
        }
    }
    // Disks inside the computer change letters too: one of the folders the item was in has to be there still.
    disk == Disk::System || kept
}

pub fn color(c: u32) -> Hsla {
    rgb(c).into()
}

/// Color of the first defined tag assigned to `path`, if any.
pub fn first_color(path: &std::path::Path, cx: &App) -> Option<Hsla> {
    cx.global::<Tags>().0.first_color(path).map(color)
}

/// Colored badge dot placed at the top-right corner of a `relative()` folder icon container.
pub fn corner_dot(tag_color: Hsla, ring: Hsla) -> Div {
    div()
        .absolute()
        .top(px(-2.))
        .right(px(-2.))
        .size(px(7.))
        .rounded_full()
        .bg(tag_color)
        .border_1()
        .border_color(ring)
}

/// Submenu items listing all defined tags with their colors to attribute/toggle on `paths`.
pub fn menu_items(paths: &[PathBuf], cx: &App) -> Vec<crate::fluent_menu::Item> {
    use crate::fluent_menu::{Item, MenuIcon};
    let store = &cx.global::<Tags>().0;
    store
        .defs
        .iter()
        .map(|d| {
            let all = !paths.is_empty() && paths.iter().all(|p| store.has(p, d.id));
            let (paths, id) = (paths.to_vec(), d.id);
            Item::action(crate::i18n::td(&d.name), MenuIcon::Dot(color(d.color)), move |_, cx| {
                update(cx, |t| t.toggle(&paths, id));
            })
            .checked(all)
        })
        .collect()
}

/// The colours a tag can have; a new one gets the next of them.
pub(crate) const COLORS: [(&str, u32); 8] = [
    ("Kırmızı", 0xFF453A),
    ("Turuncu", 0xFF9F0A),
    ("Sarı", 0xFFD60A),
    ("Yeşil", 0x30D158),
    ("Turkuaz", 0x40C8E0),
    ("Mavi", 0x0A84FF),
    ("Mor", 0xBF5AF2),
    ("Gri", 0x8E8E93),
];

/// The box that names a new tag, or renames the one given as (id, name as shown). `done` runs once a new tag is there.
pub fn name_dialog(existing: Option<(u32, String)>, done: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) {
    let title = if existing.is_some() { t!("Etiketi yeniden adlandır") } else { t!("Yeni etiket") };
    let initial = existing.as_ref().map(|e| e.1.clone()).unwrap_or_default();
    crate::prompt::show(
        title,
        None,
        Some((initial, t!("Etiket adı").to_string())),
        vec![
            crate::prompt::Button::new(t!("Kaydet"), crate::prompt::Kind::Primary, move |value, _, cx| {
                let name = value.unwrap_or_default().trim().to_string();
                if name.is_empty() {
                    return Err(t!("Bir ad yazın").to_string());
                }
                match &existing {
                    // (left as it was: the tag keeps the name it has, which every language shows in its own word)
                    Some((_, shown)) if *shown == name => {}
                    Some((id, _)) => {
                        let old = cx.global::<Tags>().0.def(*id).map(|d| d.name.clone());
                        update(cx, |t| t.rename(*id, &name));
                        if let Some(old) = old {
                            crate::bookmarks::follow_tag(cx, *id, &old, Some(&name));
                        }
                    }
                    None => {
                        update(cx, |t| {
                            t.add(&name, COLORS[t.defs.len() % COLORS.len()].1);
                        });
                        done(cx);
                    }
                }
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    );
}

/// Asks before the tag goes: it leaves every item that has it.
pub fn delete_dialog(id: u32, window: &mut Window, cx: &mut App) {
    crate::prompt::show(
        t!("Etiket silinsin mi?"),
        Some(t!("Etiket tüm öğelerden kaldırılır. Dosyalar silinmez.").to_string()),
        None,
        vec![
            crate::prompt::Button::new(t!("Sil"), crate::prompt::Kind::Danger, move |_, _, cx| {
                update(cx, |t| t.remove(id));
                crate::bookmarks::follow_tag(cx, id, "", None);
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    )
}

/// Asks before clearing a tag from every file that carries it.
pub fn clear_dialog(id: u32, window: &mut Window, cx: &mut App) {
    let n = cx.global::<Tags>().0.paths_with(id).len();
    if n == 0 {
        return;
    }
    let note = match n {
        1 => t!("Bu etiket 1 dosyadan kaldırılır. Dosya silinmez.").to_string(),
        _ => t!("Bu etiket {n} dosyadan kaldırılır. Dosyalar silinmez.").replace("{n}", &n.to_string()),
    };
    crate::prompt::show(
        t!("Etiket tüm dosyalardan kaldırılsın mı?"),
        Some(note),
        None,
        vec![
            crate::prompt::Button::new(t!("Kaldır"), crate::prompt::Kind::Danger, move |_, _, cx| {
                update(cx, |t| {
                    t.clear_tag(id);
                });
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    )
}

/// A menu row for each colour a tag can have, the tag's own one ticked.
pub fn color_items(id: u32, now: u32) -> Vec<crate::fluent_menu::Item> {
    use crate::fluent_menu::{Item, MenuIcon};
    COLORS
        .iter()
        .map(|(n, c)| {
            let c = *c;
            Item::action(crate::i18n::t(n), MenuIcon::Dot(color(c)), move |_, cx| update(cx, |t| t.recolor(id, c))).checked(c == now)
        })
        // any other colour (issue 5481); ticked when the tag has one
        .chain([
            Item::Separator,
            Item::action(t!("Kendi rengim…"), MenuIcon::Lucide(rf_ui::IconName::Palette), move |window, cx| tag_color_dialog(id, now, window, cx))
                .checked(own_tag_color(now)),
        ])
        .collect()
}

/// Whether a tag's colour is none of the ready ones.
pub(crate) fn own_tag_color(color: u32) -> bool {
    COLORS.iter().all(|(_, c)| *c != color)
}

/// Asks for the colour of the tag `id` as #RRGGBB, as the accent colour's own choice does. The box starts with the colour it has.
fn tag_color_dialog(id: u32, color: u32, window: &mut gpui::Window, cx: &mut gpui::App) {
    crate::prompt::show(
        t!("Etiket rengi"),
        Some(t!("Rengi #RRGGBB biçiminde yazın, örneğin #F7630C.").to_string()),
        Some((rf_win::accent::to_hex(color), "#F7630C".to_string())),
        vec![
            crate::prompt::Button::new(t!("Kaydet"), crate::prompt::Kind::Primary, move |text, _, cx| {
                let text = crate::settings_view::accent_answer(&text.unwrap_or_default())?;
                if let Some(c) = rf_win::accent::parse_hex(&text) {
                    update(cx, |t| t.recolor(id, c));
                }
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    );
}

/// A right click on a tag in the sidebar or on Home: what Settings offers for it (issue 4932), plus clearing it from all files.
/// `None`: the tag is gone meanwhile.
pub fn sidebar_menu(id: u32, store: &TagStore) -> Option<Vec<crate::fluent_menu::Item>> {
    use crate::fluent_menu::{Item, MenuIcon};
    use rf_ui::IconName as L;
    let def = store.def(id)?;
    // (the name as the list shows it: a tag the app came with is kept under its Turkish name, issue 320)
    let (shown, now) = (crate::i18n::td(&def.name), def.color);
    let has_items = !store.paths_with(id).is_empty();
    Some(vec![
        Item::action(t!("Yeniden adlandır"), MenuIcon::Lucide(L::Pencil), move |window, cx| {
            name_dialog(Some((id, shown.to_string())), |_| {}, window, cx)
        }),
        Item::sub(t!("Renk"), MenuIcon::Dot(color(now)), color_items(id, now)),
        Item::Separator,
        // (the order of the sidebar and the menus, and of sorting by tag: issue 236)
        Item::action(t!("Yukarı taşı"), MenuIcon::Lucide(L::ArrowUp), move |_, cx| update(cx, |t| t.shift(id, true))).enabled(store.can_shift(id, true)),
        Item::action(t!("Aşağı taşı"), MenuIcon::Lucide(L::ArrowDown), move |_, cx| update(cx, |t| t.shift(id, false))).enabled(store.can_shift(id, false)),
        Item::Separator,
        Item::action(t!("Tüm dosyalardan kaldır"), MenuIcon::Lucide(L::X), move |window, cx| {
            clear_dialog(id, window, cx)
        })
        .enabled(has_items),
        Item::action(t!("Sil"), MenuIcon::Lucide(L::Trash), move |window, cx| delete_dialog(id, window, cx)),
    ])
}

/// [`sidebar_menu`] with the tag's way onto the bookmarks bar above it, while the bar is shown (issue 2549).
pub fn place_menu(id: u32, cx: &App) -> Option<Vec<crate::fluent_menu::Item>> {
    use crate::fluent_menu::{Item, MenuIcon};
    let store = &cx.global::<Tags>().0;
    let mut items = sidebar_menu(id, store)?;
    if cx.global::<crate::settings::Settings>().bookmarks_bar {
        let bookmark = crate::bookmarks::Bookmark::for_tag(store.def(id)?);
        let add = Item::action(t!("Yer imleri çubuğuna ekle"), MenuIcon::Lucide(rf_ui::IconName::Bookmark), move |_, cx| {
            let bookmark = bookmark.clone();
            crate::bookmarks::update(cx, move |list| list.push(bookmark));
        });
        items.splice(0..0, [add, Item::Separator]);
    }
    Some(items)
}

/// How a tag joins the result of a tag query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Items that have this tag too.
    And,
    /// Also the items that have this tag.
    Or,
    /// Without the items that have this tag.
    Not,
}

/// The tags of a query like `kırmızı AND iş`, `kırmızı OR mavi NOT bitti` (after `tag:`), in
/// order. Operators are AND / OR / NOT, VE / VEYA / DEĞİL (any case) or `&`, `|`, `!`; a tag
/// name may have spaces. The first tag joins with OR unless the query starts with NOT.
/// `text` is case-folded already.
pub fn parse_query(text: &str) -> Vec<(Join, String)> {
    let mut out: Vec<(Join, String)> = Vec::new();
    let mut join = Join::Or;
    let mut name = String::new();
    let flush = |join: Join, name: &mut String, out: &mut Vec<(Join, String)>| {
        if !name.is_empty() {
            out.push((join, std::mem::take(name)));
        }
    };
    for word in text.split_whitespace() {
        let op = match word {
            "and" | "ve" | "&" | "&&" => Some(Join::And),
            "or" | "veya" | "|" | "||" => Some(Join::Or),
            "not" | "değil" | "degil" | "!" => Some(Join::Not),
            _ => None,
        };
        match op {
            Some(op) => {
                flush(join, &mut name, &mut out);
                join = op;
            }
            None => {
                if !name.is_empty() {
                    name.push(' ');
                }
                name.push_str(word);
            }
        }
    }
    flush(join, &mut name, &mut out);
    out
}

/// The paths a tag query gives: the terms are applied left to right (no brackets). `with`
/// gives the paths of a tag by its (case-folded) name, empty for a name no tag has; `all` is
/// every tagged path (what a query starting with NOT takes from).
pub fn eval_query(terms: &[(Join, String)], with: &dyn Fn(&str) -> Vec<PathBuf>, all: &dyn Fn() -> Vec<PathBuf>) -> Vec<PathBuf> {
    use std::collections::BTreeSet;
    let mut set: BTreeSet<PathBuf> = BTreeSet::new();
    for (i, (join, name)) in terms.iter().enumerate() {
        let tagged: BTreeSet<PathBuf> = with(name).into_iter().collect();
        match join {
            Join::Or => set.extend(tagged),
            Join::And => set.retain(|p| tagged.contains(p)),
            Join::Not => {
                if i == 0 {
                    set = all().into_iter().collect();
                }
                set.retain(|p| !tagged.contains(p));
            }
        }
    }
    set.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::{Join, eval_query, parse_query};
    use std::path::PathBuf;

    #[test]
    fn tag_queries_with_and_or_not() {
        assert_eq!(parse_query("kırmızı"), vec![(Join::Or, "kırmızı".into())]);
        assert_eq!(parse_query("kırmızı and iş dosyası"), vec![(Join::Or, "kırmızı".into()), (Join::And, "iş dosyası".into())]);
        assert_eq!(parse_query("kırmızı veya mavi değil bitti"), vec![(Join::Or, "kırmızı".into()), (Join::Or, "mavi".into()), (Join::Not, "bitti".into())]);
        assert_eq!(parse_query("not bitti"), vec![(Join::Not, "bitti".into())]);
        assert_eq!(parse_query("  "), vec![]);

        let p = |s: &str| PathBuf::from(s);
        let with = |name: &str| -> Vec<PathBuf> {
            match name {
                "kırmızı" => vec![p("a"), p("b")],
                "mavi" => vec![p("b"), p("c")],
                "bitti" => vec![p("c")],
                _ => Vec::new(),
            }
        };
        let all = || vec![p("a"), p("b"), p("c")];
        let run = |q: &str| eval_query(&parse_query(q), &with, &all);
        assert_eq!(run("kırmızı"), vec![p("a"), p("b")]);
        assert_eq!(run("kırmızı and mavi"), vec![p("b")]);
        assert_eq!(run("kırmızı or mavi"), vec![p("a"), p("b"), p("c")]);
        assert_eq!(run("kırmızı or mavi not bitti"), vec![p("a"), p("b")]);
        assert_eq!(run("not kırmızı"), vec![p("c")]);
        // a name no tag has: nothing with AND, no change with OR / NOT
        assert!(run("kırmızı and yok").is_empty());
        assert_eq!(run("kırmızı or yok"), vec![p("a"), p("b")]);
    }
}

#[cfg(test)]
mod sidebar_tests {
    use super::{COLORS, sidebar_menu};
    use crate::fluent_menu::{Item, Sub};
    use rf_core::tags::TagStore;

    /// Issue 4932: a tag's row in the sidebar offers a new name, a colour (its own one ticked) and deleting; a tag that is gone has
    /// no menu.
    #[test]
    fn a_tag_in_the_sidebar_has_its_own_menu() {
        let mut store = TagStore::default();
        let id = store.add("iş", COLORS[2].1);
        let menu = sidebar_menu(id, &store).unwrap();
        assert!(matches!(
            &menu[..],
            [
                Item::Action { .. },
                Item::Sub { .. },
                Item::Separator,
                Item::Action { enabled: true, .. },  // the newest tag stands last: up
                Item::Action { enabled: false, .. }, // but not down
                Item::Separator,
                Item::Action { enabled: false, .. },
                Item::Action { .. }
            ]
        ));
        store.toggle(&[std::path::PathBuf::from(r"C:\Work\a.txt")], id);
        let with_items = sidebar_menu(id, &store).unwrap();
        assert!(matches!(
            &with_items[..],
            [.., Item::Separator, Item::Action { enabled: true, .. }, Item::Action { .. }]
        ));
        let Item::Sub { items: Sub::Items(colors), .. } = &menu[1] else { panic!("the colours are a submenu") };
        let ticked: Vec<usize> = colors.iter().enumerate().filter(|(_, i)| matches!(i, Item::Action { checked: true, .. })).map(|(n, _)| n).collect();
        // (the ready colours, a line and "My own colour")
        assert_eq!((colors.len(), ticked), (COLORS.len() + 2, vec![2]));
        store.remove(id);
        assert!(sidebar_menu(id, &store).is_none());
    }
}

#[cfg(test)]
mod prune_tests {
    use super::{Disk, disk_of};
    use std::path::Path;

    fn is_gone(p: &Path) -> bool {
        super::is_gone(p, &[], disk_of)
    }

    /// Another stick under the letter of the one that was tagged, a cloud folder that is signed out and a link that leads nowhere now:
    /// the items are missing and nobody deleted them.
    #[test]
    fn an_item_that_may_only_be_away_keeps_its_tags() {
        let dir = std::env::temp_dir().join(format!("rf-tags-away-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Photos").join("a.jpg");
        assert!(super::is_gone(&file, &[], |_| Disk::System));
        assert!(super::is_gone(&file, &[], |_| Disk::Inside), "a folder it was in is there: the same disk");
        assert!(!super::is_gone(&file, &[], |_| Disk::Other), "a stick, a card, a share");
        let nowhere = super::root_of(&dir).join(format!("rf-tags-nowhere-{}", std::process::id())).join("a.jpg");
        assert!(!super::is_gone(&nowhere, &[], |_| Disk::Inside), "nothing says it is the same disk");
        assert!(super::is_gone(&nowhere, &[], |_| Disk::System));
        let cloud = std::path::PathBuf::from(dir.to_string_lossy().to_uppercase());
        assert!(!super::is_gone(&file, &[cloud], |_| Disk::System), "in a cloud folder");
        assert!(super::is_gone(&file, &[dir.join("Pho")], |_| Disk::System), "beside a cloud folder of a similar name");
        #[cfg(windows)]
        {
            let (target, link) = (dir.join("volume"), dir.join("link"));
            std::fs::create_dir_all(&target).unwrap();
            rf_win::junction::point(&link, &target).unwrap();
            assert!(!super::is_gone(&link.join("a.jpg"), &[], |_| Disk::System), "through a link");
            // Windows looks for "Studio Inc." as "Studio Inc" when it is not asked for the name as it is written
            for name in ["Studio Inc.", "Studio "] {
                let studio = dir.join(name);
                std::fs::create_dir_all(rf_win::wide::from_wide(&rf_win::wide::long_path(&studio))).unwrap();
                assert!(!super::missing(&studio), "{name:?} is there");
                assert!(!super::is_gone(&studio, &[], |_| Disk::System));
                assert!(super::is_gone(&studio.join("a.jpg"), &[], |_| Disk::Inside), "deleted from {name:?}");
            }
            assert!(super::missing(&dir.join("Studio Inc")), "another name");
        }
        #[cfg(windows)]
        let dir = std::path::PathBuf::from(rf_win::wide::from_wide(&rf_win::wide::long_path(&dir)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Issue 1722: a tagged item deleted from a drive that is there is gone; one that exists, one on a share, and one on a drive that
    /// is not there now are kept.
    #[test]
    fn only_an_item_missing_from_a_present_drive_is_gone() {
        let dir = std::env::temp_dir().join(format!("rf-tags-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("etiketli.txt");
        std::fs::write(&file, b"x").unwrap();
        assert!(!is_gone(&file));
        std::fs::remove_file(&file).unwrap();
        assert!(is_gone(&file));
        assert!(!is_gone(std::path::Path::new(r"\\server\share\yok.txt")));
        let absent = ('D'..='Z').map(|l| format!("{l}:\\")).find(|r| !std::path::Path::new(r).exists());
        if let Some(root) = absent {
            assert!(!is_gone(&std::path::Path::new(&root).join("yok.txt")), "an unplugged drive keeps its tags");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
