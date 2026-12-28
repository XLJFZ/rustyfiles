//! Comparing two folder trees: "Compare panes" with the subfolders. Each pair of folders that both sides have is compared the way
//! [`panecompare`] compares the two panes (by name, time and size, and by contents when asked), and a folder is known to differ
//! inside when anything under it does.
//!
//! The walk reads nothing itself: the caller hands it the listings through a [`TreeSource`], so the tests walk trees held in
//! memory and the app reads the disk on a background thread. What it finds goes to a callback as it is found; nothing is
//! collected here.
//!
//! What the walk does not do, and why:
//! - It never enters a link (a symbolic link, a junction or a mount point: `TreeItem::link`). A link can point out of the tree
//!   (`C:\Users\me\Documents\My Music` style junctions, a link to another drive) or back above itself, and then the walk would
//!   compare what is not in the folders the user chose, or circle until the path is too long. Two links of the same name, or a
//!   link against a folder, count as equal here, as two folders do in a comparison without subfolders; they are counted in
//!   [`Outcome::links_not_entered`]. Cloud placeholders and deduplicated files are reparse points as well, but they are not
//!   links (the folder listing says which is which) and are walked like any folder.
//! - It does not enter a folder that only one side has (it is marked as missing on the other side as a whole), nor a folder that
//!   is a file on the other side.
//! - It stops going deeper at [`Options::max_depth`]: with links not followed no loop is possible, but a tree can still be made
//!   deeper than any stack of ours should go.
//!
//! Memory: the walk is depth first and keeps, for each folder on the way down, only the names of its subfolders still to be
//! walked; the two listings of a folder are dropped as soon as they are compared. So it holds at most (depth × subfolders of one
//! folder) names, however many files the trees hold, and [`Outcome::peak_pending`] says how many it held. The caller decides
//! what it keeps of what is found.

use std::collections::HashMap;

use crate::panecompare::{self, ContentChecks, ContentPair, Item, Mark, name_key};

/// The left or the right tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

/// One item of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeItem {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// Unix time in milliseconds; 0 = unknown.
    pub modified_ms: i64,
    /// A symbolic link, a junction or a mount point: never entered (see the module's notes).
    pub link: bool,
}

/// Where the walk gets its listings and, when asked to, the answer to whether two files have the same contents.
pub trait TreeSource {
    /// The items of the folder at `rel` on `side`: `rel` is the path under that side's root, that side's own names joined by `\`
    /// ("" for the root itself).
    fn list(&mut self, side: Side, rel: &str) -> std::io::Result<Vec<TreeItem>>;

    /// Whether the file at `left` (under the left root) and the one at `right` have the same bytes; `None` when the reading was
    /// cancelled. Asked only with [`Options::contents`], for files of the same name, size and time; `pair` holds those facts (a
    /// source may answer from a check made earlier on the same facts instead of reading).
    fn same_content(&mut self, _left: &str, _right: &str, _pair: &ContentPair) -> std::io::Result<Option<bool>> {
        Ok(Some(true))
    }
}

/// How deep the walk goes by default: far deeper than real trees (Windows' own tools give up long before), not so deep that a
/// made-up tree costs much.
pub const MAX_DEPTH: usize = 256;

/// The unreadable places kept with their error; the others are only counted.
pub const MAX_REPORTED: usize = 50;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Files of the same name, size and time are read and compared byte by byte.
    pub contents: bool,
    /// Folders this many levels below the roots are not entered.
    pub max_depth: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { contents: false, max_depth: MAX_DEPTH }
    }
}

/// An item that differs: its marks as [`panecompare`] gives them, on the side or sides that have it.
#[derive(Clone, Copy, Debug)]
pub struct Found<'a> {
    /// The path under the roots made of the names' [`name_key`]s joined by `\`: the same on both sides.
    pub key: &'a str,
    /// The path under the left root, in the left side's own names; `None` when the left side has no such item.
    pub left: Option<&'a str>,
    pub right: Option<&'a str>,
    pub left_mark: Option<Mark>,
    pub right_mark: Option<Mark>,
}

/// A folder that could not be listed, or a pair of files that could not be read for a contents check (`side` is then `None` and
/// `path` the left file's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    pub side: Option<Side>,
    pub path: String,
    pub error: String,
}

/// What a walk did.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Anything differs anywhere (as far as the walk got).
    pub differs: bool,
    /// Listings asked for (each side's folder counts once).
    pub folders_listed: u64,
    /// Items in those listings.
    pub items_seen: u64,
    /// Pairs of files read for a contents check.
    pub files_read: u64,
    /// The first [`MAX_REPORTED`] places that could not be read, and how many there were in all.
    pub unreadable: Vec<Unreadable>,
    pub unreadable_count: usize,
    /// Pairs of same-named folders where one or both are links, not entered.
    pub links_not_entered: usize,
    /// Pairs of folders not entered for being deeper than [`Options::max_depth`].
    pub too_deep: usize,
    /// The most subfolder names waiting to be walked at one time: the walk's memory.
    pub peak_pending: usize,
    /// The walk was cancelled: what it found before that is true, but it did not see everything.
    pub cancelled: bool,
}

impl Outcome {
    /// Everything was walked and read: no cancel, no unreadable place, no folder left out for its depth.
    pub fn complete(&self) -> bool {
        !self.cancelled && self.unreadable_count == 0 && self.too_deep == 0
    }

    fn unreadable(&mut self, side: Option<Side>, path: &str, error: std::io::Error) {
        self.unreadable_count += 1;
        if self.unreadable.len() < MAX_REPORTED {
            self.unreadable.push(Unreadable { side, path: path.to_string(), error: error.to_string() });
        }
    }
}

/// A subfolder that both sides have, to be walked.
struct Child {
    left: String,
    right: String,
    key: String,
}

/// A pair of folders being walked.
struct Frame {
    left: String,
    right: String,
    key: String,
    pending: Vec<Child>,
    differs: bool,
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else { format!("{parent}\\{name}") }
}

/// The key (as [`Found::key`] has it) of the item `name` in the folder whose key is `parent`.
pub fn child_key(parent: &str, name: &str) -> String {
    join(parent, &name_key(name))
}

/// The key of the folder `dir` under `root` ("" for the root itself), or `None` when `dir` is not under `root`.
pub fn key_under(root: &std::path::Path, dir: &std::path::Path) -> Option<String> {
    let rest = dir.strip_prefix(root).ok()?;
    let mut key = String::new();
    for c in rest.components() {
        let std::path::Component::Normal(name) = c else { return None };
        key = child_key(&key, &name.to_string_lossy());
    }
    Some(key)
}

/// Walks the two trees of `source` from their roots, giving every item that differs to `found` (a folder with something different
/// inside as [`Mark::DiffersInside`] on both sides, after its contents). `cancelled` is asked before every listing and every file
/// read.
pub fn walk(source: &mut dyn TreeSource, opts: &Options, cancelled: &dyn Fn() -> bool, found: &mut dyn FnMut(&Found)) -> Outcome {
    let mut out = Outcome::default();
    let mut stack: Vec<Frame> = Vec::new();
    let mut pending_now = 0usize;
    if let Some(root) = level(source, opts, cancelled, String::new(), String::new(), String::new(), &mut out, found) {
        pending_now += root.pending.len();
        out.peak_pending = pending_now;
        stack.push(root);
    }
    loop {
        let depth = stack.len();
        let Some(top) = stack.last_mut() else { break };
        // (after a cancel the folders on the way down are still closed below: what they were found to hold is still true)
        let next = if out.cancelled { None } else { top.pending.pop() };
        if let Some(child) = next {
            pending_now -= 1;
            if depth > opts.max_depth {
                out.too_deep += 1;
                continue;
            }
            let (left, right, key) = (join(&top.left, &child.left), join(&top.right, &child.right), join(&top.key, &child.key));
            if let Some(frame) = level(source, opts, cancelled, left, right, key, &mut out, found) {
                pending_now += frame.pending.len();
                out.peak_pending = out.peak_pending.max(pending_now);
                stack.push(frame);
            }
            continue;
        }
        let done = stack.pop().expect("the top frame is there");
        pending_now -= done.pending.len();
        match stack.last_mut() {
            Some(parent) => {
                if done.differs {
                    parent.differs = true;
                    let mark = Some(Mark::DiffersInside);
                    found(&Found { key: &done.key, left: Some(&done.left), right: Some(&done.right), left_mark: mark, right_mark: mark });
                }
            }
            None => out.differs = done.differs,
        }
    }
    out
}

fn as_item(t: &TreeItem) -> Item<'_> {
    Item { name: &t.name, dir: t.dir, size: t.size, modified_ms: t.modified_ms }
}

/// One side's listing of `rel`, or `None` (noted in `out`) when it cannot be read.
fn list_side(source: &mut dyn TreeSource, side: Side, rel: &str, out: &mut Outcome) -> Option<Vec<TreeItem>> {
    out.folders_listed += 1;
    match source.list(side, rel) {
        Ok(items) => {
            out.items_seen += items.len() as u64;
            Some(items)
        }
        Err(e) => {
            out.unreadable(Some(side), rel, e);
            None
        }
    }
}

/// Compares one pair of folders: what differs in them goes to `found`, and the subfolders both have (links left out) are what the
/// returned frame has still to walk. `None` when the walk was cancelled or a side could not be listed.
#[allow(clippy::too_many_arguments)]
fn level(
    source: &mut dyn TreeSource,
    opts: &Options,
    cancelled: &dyn Fn() -> bool,
    left_rel: String,
    right_rel: String,
    key: String,
    out: &mut Outcome,
    found: &mut dyn FnMut(&Found),
) -> Option<Frame> {
    if cancelled() {
        out.cancelled = true;
        return None;
    }
    let l = list_side(source, Side::Left, &left_rel, out)?;
    let r = list_side(source, Side::Right, &right_rel, out)?;
    let (li, ri): (Vec<Item>, Vec<Item>) = (l.iter().map(as_item).collect(), r.iter().map(as_item).collect());
    let mut checks = ContentChecks::new();
    if opts.contents {
        for pair in panecompare::content_pairs(&li, &ri, &ContentChecks::new()) {
            if cancelled() {
                out.cancelled = true;
                break;
            }
            let left = join(&left_rel, &pair.left_name);
            match source.same_content(&left, &join(&right_rel, &pair.right_name), &pair) {
                Ok(Some(same)) => {
                    out.files_read += 1;
                    checks.insert(pair.key.clone(), pair.checked(same));
                }
                Ok(None) => {
                    out.cancelled = true;
                    break;
                }
                Err(e) => out.unreadable(None, &left, e),
            }
        }
    }
    let c = panecompare::compare(&li, &ri, &checks);
    let mut frame = Frame { differs: c.left.summary.total() + c.right.summary.total() > 0, pending: Vec::new(), left: left_rel, right: right_rel, key };
    let right_by_key: HashMap<String, &TreeItem> = r.iter().map(|t| (name_key(&t.name), t)).collect();
    for t in &l {
        let k = name_key(&t.name);
        let other = right_by_key.get(&k).copied();
        let (lm, rm) = (c.left.by_key.get(&k).copied(), c.right.by_key.get(&k).copied());
        if lm.is_some() || rm.is_some() {
            let right = other.map(|o| join(&frame.right, &o.name));
            found(&Found { key: &join(&frame.key, &k), left: Some(&join(&frame.left, &t.name)), right: right.as_deref(), left_mark: lm, right_mark: rm });
        } else if let Some(o) = other.filter(|o| t.dir && o.dir) {
            if t.link || o.link {
                out.links_not_entered += 1;
            } else {
                frame.pending.push(Child { left: t.name.clone(), right: o.name.clone(), key: k });
            }
        }
    }
    for t in &r {
        let k = name_key(&t.name);
        if c.right.by_key.get(&k) == Some(&Mark::Unique) {
            let right = join(&frame.right, &t.name);
            found(&Found { key: &join(&frame.key, &k), left: None, right: Some(&right), left_mark: None, right_mark: Some(Mark::Unique) });
        }
    }
    // (walked in the order listed: `walk` takes them from the end)
    frame.pending.reverse();
    Some(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashSet;

    const T: i64 = 1_700_000_000_000;
    const DIR: u64 = u64::MAX;
    const LINK: u64 = u64::MAX - 1;

    /// A tree in memory: listings by path. `("a\\b\\c.txt", 5, T)` is a file (its folders are made), `("a\\", DIR, _)` a folder,
    /// `("a\\", LINK, _)` a link to a folder.
    fn tree(items: &[(&str, u64, i64)]) -> HashMap<String, Vec<TreeItem>> {
        let mut map: HashMap<String, Vec<TreeItem>> = HashMap::new();
        map.insert(String::new(), Vec::new());
        for &(path, size, time) in items {
            let path = path.trim_end_matches('\\');
            let parts: Vec<&str> = path.split('\\').collect();
            for i in 0..parts.len() {
                let parent = parts[..i].join("\\");
                let name = parts[i];
                let last = i + 1 == parts.len();
                let dir = !last || size == DIR || size == LINK;
                let item = TreeItem {
                    name: name.to_string(),
                    dir,
                    size: if dir { 0 } else { size },
                    modified_ms: if last { time } else { T },
                    link: last && size == LINK,
                };
                let list = map.entry(parent).or_default();
                if !list.iter().any(|t| t.name == name) {
                    list.push(item);
                }
                if dir && !(last && size == LINK) {
                    map.entry(parts[..=i].join("\\")).or_default();
                }
            }
        }
        map
    }

    #[derive(Default)]
    struct Mem {
        left: HashMap<String, Vec<TreeItem>>,
        right: HashMap<String, Vec<TreeItem>>,
        listed: Vec<(Side, String)>,
        denied: Vec<(Side, String)>,
        /// Left paths of files whose contents differ from the right one's.
        other_contents: HashSet<String>,
        reads: Cell<usize>,
    }

    impl Mem {
        fn new(left: &[(&str, u64, i64)], right: &[(&str, u64, i64)]) -> Self {
            Mem { left: tree(left), right: tree(right), ..Default::default() }
        }
    }

    impl TreeSource for Mem {
        fn list(&mut self, side: Side, rel: &str) -> std::io::Result<Vec<TreeItem>> {
            self.listed.push((side, rel.to_string()));
            if self.denied.contains(&(side, rel.to_string())) {
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"));
            }
            let map = if side == Side::Left { &self.left } else { &self.right };
            map.get(rel).cloned().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("no folder {rel}")))
        }

        fn same_content(&mut self, left: &str, _right: &str, _pair: &ContentPair) -> std::io::Result<Option<bool>> {
            self.reads.set(self.reads.get() + 1);
            Ok(Some(!self.other_contents.contains(left)))
        }
    }

    /// What was found, as (key, left path, right path, left mark, right mark), sorted by key.
    type Row = (String, Option<String>, Option<String>, Option<Mark>, Option<Mark>);

    fn run(src: &mut dyn TreeSource, opts: &Options, cancelled: &dyn Fn() -> bool) -> (Vec<Row>, Outcome) {
        let mut rows: Vec<Row> = Vec::new();
        let out = walk(src, opts, cancelled, &mut |f| {
            rows.push((f.key.to_string(), f.left.map(str::to_string), f.right.map(str::to_string), f.left_mark, f.right_mark))
        });
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        (rows, out)
    }

    fn find<'a>(rows: &'a [Row], key: &str) -> Option<&'a Row> {
        rows.iter().find(|r| r.0 == key)
    }

    fn marks(rows: &[Row], key: &str) -> (Option<Mark>, Option<Mark>) {
        find(rows, key).map_or((None, None), |r| (r.3, r.4))
    }

    const NEVER: &dyn Fn() -> bool = &|| false;

    #[test]
    fn equal_trees_have_nothing_to_show() {
        let items = [("a\\b\\c.txt", 5, T), ("a\\d.txt", 7, T), ("e\\", DIR, T), ("f.txt", 1, T)];
        let mut src = Mem::new(&items, &items);
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert!(rows.is_empty(), "{rows:?}");
        assert!(!out.differs);
        assert!(out.complete());
        // every folder of each side listed once: root, a, a\b, e
        assert_eq!(out.folders_listed, 8);
    }

    #[test]
    fn what_one_side_lacks_deep_down_is_unique_and_its_folders_differ_inside() {
        let left = [("a\\b\\only.txt", 5, T), ("a\\b\\same.txt", 5, T), ("a\\x.txt", 1, T)];
        let right = [("a\\b\\same.txt", 5, T), ("a\\c\\deep\\y.txt", 1, T), ("a\\x.txt", 1, T)];
        let mut src = Mem::new(&left, &right);
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert_eq!(marks(&rows, "a\\b\\only.txt"), (Some(Mark::Unique), None));
        assert_eq!(find(&rows, "a\\b\\only.txt").unwrap().1.as_deref(), Some("a\\b\\only.txt"));
        assert_eq!(marks(&rows, "a\\c"), (None, Some(Mark::Unique)));
        assert_eq!(marks(&rows, "a\\b"), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)));
        assert_eq!(marks(&rows, "a"), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)));
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert!(out.differs);
        // a folder only one side has is not walked: it is missing on the other side as a whole
        assert!(!src.listed.iter().any(|(_, p)| p.starts_with("a\\c")), "{:?}", src.listed);
    }

    #[test]
    fn a_folder_that_differs_only_deep_inside_is_marked_all_the_way_up() {
        let mut left = vec![("top\\mid\\low\\f.txt", 5, T), ("top\\other\\g.txt", 1, T), ("calm\\h.txt", 1, T)];
        let mut right = left.clone();
        left.push(("top\\mid\\low\\changed.txt", 5, T + 60_000));
        right.push(("top\\mid\\low\\changed.txt", 5, T));
        let mut src = Mem::new(&left, &right);
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert_eq!(marks(&rows, "top\\mid\\low\\changed.txt"), (Some(Mark::Newer), Some(Mark::Older)));
        for folder in ["top\\mid\\low", "top\\mid", "top"] {
            assert_eq!(marks(&rows, folder), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)), "{folder}");
        }
        // the folders where nothing differs are not mentioned
        assert!(find(&rows, "top\\other").is_none());
        assert!(find(&rows, "calm").is_none());
        assert_eq!(rows.len(), 4);
        assert!(out.differs && out.complete());
    }

    #[test]
    fn a_file_against_a_folder_differs_in_kind_and_is_not_entered() {
        let left = [("x", 5, T)];
        let right = [("x\\inside.txt", 5, T)];
        let mut src = Mem::new(&left, &right);
        let (rows, _) = run(&mut src, &Options::default(), NEVER);
        assert_eq!(marks(&rows, "x"), (Some(Mark::KindDiffers), Some(Mark::KindDiffers)));
        assert_eq!(rows.len(), 1);
        assert!(!src.listed.iter().any(|(_, p)| p == "x"));
    }

    /// Two folders of one side that differ in case are each walked against their own.
    #[test]
    #[cfg(target_os = "linux")]
    fn folders_that_differ_in_case_are_two_on_linux() {
        let left = [("Docs\\x.txt", 1, T), ("docs\\x.txt", 2, T)];
        let mut src = Mem::new(&left, &[("Docs\\x.txt", 1, T), ("docs\\x.txt", 3, T)]);
        let (rows, _) = run(&mut src, &Options::default(), NEVER);
        assert_eq!(marks(&rows, "docs\\x.txt"), (Some(Mark::Differs), Some(Mark::Differs)));
        assert!(find(&rows, "Docs").is_none(), "{rows:?}");
    }

    #[test]
    #[cfg(not(target_os = "linux"))]
    fn names_meet_whatever_their_case_and_each_side_is_listed_by_its_own_names() {
        let left = [("Photos\\A.JPG", 5, T), ("Docs\\x.txt", 1, T)];
        let right = [("photos\\a.jpg", 5, T), ("docs\\X.TXT", 2, T)];
        let mut src = Mem::new(&left, &right);
        let (rows, _) = run(&mut src, &Options::default(), NEVER);
        assert!(find(&rows, "photos").is_none(), "{rows:?}");
        let x = find(&rows, "docs\\x.txt").expect("the file that differs");
        assert_eq!((x.1.as_deref(), x.2.as_deref()), (Some("Docs\\x.txt"), Some("docs\\X.TXT")));
        assert_eq!((x.3, x.4), (Some(Mark::Differs), Some(Mark::Differs)));
        let docs = find(&rows, "docs").unwrap();
        assert_eq!((docs.1.as_deref(), docs.2.as_deref()), (Some("Docs"), Some("docs")));
        assert!(src.listed.contains(&(Side::Left, "Photos".into())) && src.listed.contains(&(Side::Right, "photos".into())));
        // the dotless ı stays another letter at depth too, as in one folder (`panecompare::name_key`)
        let mut src = Mem::new(&[("d\\kır.txt", 1, T)], &[("d\\kir.txt", 1, T)]);
        let (rows, _) = run(&mut src, &Options::default(), NEVER);
        assert_eq!(marks(&rows, "d\\kır.txt"), (Some(Mark::Unique), None));
        assert_eq!(marks(&rows, "d\\kir.txt"), (None, Some(Mark::Unique)));
    }

    #[test]
    fn links_and_junctions_are_never_entered() {
        // "loop" stands for a junction back to the root on both sides, "out" for a link to another drive against a real folder:
        // walking either would compare what is not in the trees, or never end
        let left = [("loop\\", LINK, T), ("out\\", LINK, T), ("a.txt", 1, T)];
        let right = [("loop\\", LINK, T), ("out\\real.txt", 3, T), ("a.txt", 1, T)];
        let mut src = Mem::new(&left, &right);
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert!(rows.is_empty(), "{rows:?}");
        assert_eq!(out.links_not_entered, 2);
        assert_eq!(src.listed, vec![(Side::Left, String::new()), (Side::Right, String::new())]);
    }

    #[test]
    fn an_unreadable_folder_is_reported_and_the_rest_is_walked() {
        let left = [("locked\\a.txt", 1, T), ("open\\b.txt", 1, T)];
        let right = [("locked\\a.txt", 2, T), ("open\\b.txt", 2, T)];
        let mut src = Mem::new(&left, &right);
        src.denied.push((Side::Right, "locked".into()));
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert_eq!(out.unreadable_count, 1);
        assert_eq!(out.unreadable[0].side, Some(Side::Right));
        assert_eq!(out.unreadable[0].path, "locked");
        assert!(!out.complete());
        // what could not be read is not said to differ (nor to be the same: the outcome says it was not read)
        assert!(find(&rows, "locked").is_none());
        assert_eq!(marks(&rows, "open"), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)));
        // an unreadable root is reported too
        let mut src = Mem::new(&left, &right);
        src.denied.push((Side::Left, String::new()));
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert!(rows.is_empty());
        assert_eq!(out.unreadable_count, 1);
        assert!(!out.differs);
    }

    #[test]
    fn a_cancelled_walk_stops_and_keeps_what_it_found() {
        let mut left = Vec::new();
        let mut right = Vec::new();
        let names: Vec<String> = (0..20).map(|i| format!("d{i:02}\\f.txt")).collect();
        for n in &names {
            left.push((n.as_str(), 1, T));
            right.push((n.as_str(), 2, T));
        }
        let mut src = Mem::new(&left, &right);
        let calls = Cell::new(0usize);
        // cancelled once the root and two folders were listed (two listings each)
        let cancel = || {
            calls.set(calls.get() + 1);
            calls.get() > 3
        };
        let (rows, out) = run(&mut src, &Options::default(), &cancel);
        assert!(out.cancelled && !out.complete());
        assert_eq!(src.listed.len(), 6);
        // the two folders walked are marked, with their files, and no others
        assert_eq!(rows.iter().filter(|r| r.3 == Some(Mark::DiffersInside)).count(), 2, "{rows:?}");
        assert_eq!(marks(&rows, "d00"), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)));
        assert_eq!(marks(&rows, "d00\\f.txt"), (Some(Mark::Differs), Some(Mark::Differs)));
    }

    #[test]
    fn contents_are_read_only_when_asked_and_mark_the_folders_above() {
        let items = [("a\\b\\same.bin", 9, T), ("a\\b\\other.bin", 9, T), ("a\\b\\empty.bin", 0, T), ("c.bin", 3, T)];
        let mut src = Mem::new(&items, &items);
        src.other_contents.insert("a\\b\\other.bin".into());
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert!(rows.is_empty());
        assert_eq!(src.reads.get(), 0, "nothing is read unless asked");
        assert_eq!(out.files_read, 0);
        let (rows, out) = run(&mut src, &Options { contents: true, ..Options::default() }, NEVER);
        assert_eq!(marks(&rows, "a\\b\\other.bin"), (Some(Mark::ContentDiffers), Some(Mark::ContentDiffers)));
        assert_eq!(marks(&rows, "a"), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)));
        assert!(find(&rows, "a\\b\\same.bin").is_none());
        // the empty file is equal without reading it
        assert_eq!(out.files_read, 3);
    }

    #[test]
    fn folders_too_deep_are_left_out_and_counted() {
        let left = [("a\\b\\c\\d\\f.txt", 1, T)];
        let right = [("a\\b\\c\\d\\f.txt", 2, T)];
        let mut src = Mem::new(&left, &right);
        let (rows, out) = run(&mut src, &Options { max_depth: 2, ..Options::default() }, NEVER);
        // root, a and a\b are walked; a\b\c is not entered
        assert_eq!(out.too_deep, 1);
        assert!(rows.is_empty(), "{rows:?}");
        assert!(!out.complete());
    }

    #[test]
    fn keys_of_folders_under_a_root() {
        let root = std::path::Path::new("base");
        assert_eq!(key_under(root, root).as_deref(), Some(""));
        assert_eq!(key_under(root, std::path::Path::new("elsewhere")), None);
        // (Linux tells names apart by case)
        let [folder, photo] = if cfg!(target_os = "linux") { ["Photos\\İz", "A.JPG"] } else { ["photos\\i\u{307}z", "a.jpg"] };
        assert_eq!(key_under(root, &root.join("Photos").join("İz")).as_deref(), Some(folder));
        assert_eq!(child_key("photos", "A.JPG"), format!("photos\\{photo}"));
        assert_eq!(child_key("", "A.JPG"), photo);
    }

    /// 100 folders of 10 folders of 100 files on each side, made up as they are listed (nothing is held), with one file of
    /// another size deep down on the right.
    struct Big {
        listed: HashMap<(Side, String), usize>,
    }

    impl TreeSource for Big {
        fn list(&mut self, side: Side, rel: &str) -> std::io::Result<Vec<TreeItem>> {
            *self.listed.entry((side, rel.to_string())).or_default() += 1;
            let depth = if rel.is_empty() { 0 } else { rel.matches('\\').count() + 1 };
            let dir = |name: String| TreeItem { name, dir: true, size: 0, modified_ms: T, link: false };
            Ok(match depth {
                0 => (0..100).map(|i| dir(format!("d{i:03}"))).collect(),
                1 => (0..10).map(|i| dir(format!("s{i}"))).collect(),
                _ => (0..100)
                    .map(|i| {
                        let odd = side == Side::Right && rel == "d042\\s7" && i == 13;
                        TreeItem { name: format!("f{i:02}"), dir: false, size: if odd { 11 } else { 10 }, modified_ms: T, link: false }
                    })
                    .collect(),
            })
        }
    }

    #[test]
    fn a_hundred_thousand_files_are_walked_once_with_little_held() {
        let mut src = Big { listed: HashMap::new() };
        let (rows, out) = run(&mut src, &Options::default(), NEVER);
        assert_eq!(marks(&rows, "d042\\s7\\f13"), (Some(Mark::Differs), Some(Mark::Differs)));
        assert_eq!(marks(&rows, "d042\\s7"), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)));
        assert_eq!(marks(&rows, "d042"), (Some(Mark::DiffersInside), Some(Mark::DiffersInside)));
        assert_eq!(rows.len(), 3);
        // the work: each of the 1,101 folders of each side listed exactly once, each of the 101,100 items seen once
        assert_eq!(out.folders_listed, 2 * (1 + 100 + 1_000));
        assert!(src.listed.values().all(|&n| n == 1));
        assert_eq!(src.listed.len(), 2 * 1_101);
        assert_eq!(out.items_seen, 2 * (100 + 1_000 + 100_000));
        // the memory: never more names waiting than one folder's subfolders on each level of the way down
        assert!(out.peak_pending <= 100 + 10, "{}", out.peak_pending);
        assert!(out.complete());
    }
}
