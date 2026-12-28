//! Extraction preflight for names that collide on the destination (issue 5103).
//!
//! A ZIP or RAR made on Linux or macOS can hold two files whose names differ only by case
//! (`icons/appimage.ico` and `icons/Appimage.ico`). Windows compares those names without case, so
//! extracting both into one folder gives the second entry a numbered name unless the user chose a
//! policy. Nothing here touches the disk: `plan` groups the listed members and `CollisionFilter`
//! leaves out the entries a chosen policy does not extract.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::{ArchiveEntry, sanitize};

/// One member taking part in a name collision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictEntry {
    /// The member name as the archive stores it.
    pub path: String,
    /// The relative path it would be written under, `/`-separated.
    pub dest: String,
    pub size: u64,
    pub is_dir: bool,
    pub modified_ms: i64,
    /// Exact relative path for the filter (separators of the current platform).
    rel: PathBuf,
    /// Position in the archive's listing; the first or last entry of a collision is chosen by it.
    order: usize,
}

impl ConflictEntry {
    fn key(&self) -> MemberKey {
        (self.dest.clone(), self.is_dir)
    }
}

/// The members that share one folded name, in archive order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseConflict {
    /// The folded, `/`-separated name the destination compares by.
    pub name: String,
    pub entries: Vec<ConflictEntry>,
}

/// What the user chose for every collision in the archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollisionChoice {
    /// Extract all of them; a later duplicate gets a number, as extraction did before. When a file
    /// meets a folder at the same name, the folder keeps the bare name and the file gets the number.
    #[default]
    KeepBoth,
    /// Extract only the first entry of each collision.
    KeepFirst,
    /// Extract only the last entry of each collision.
    KeepLast,
}

type MemberKey = (String, bool);

/// Groups `entries` whose destination paths collide.
///
/// `case_insensitive` is the target file system's rule (Windows here). Even on a case-sensitive
/// file system exact duplicate member names collide; differing case alone does not. Symbolic links
/// are left to extraction's link handling. Directories that only differ by case merge and are not
/// reported; a file against a directory (explicit or needed by a child entry) is a collision.
pub fn plan(entries: &[ArchiveEntry], case_insensitive: bool) -> Vec<CaseConflict> {
    let ordered: Vec<(usize, &ArchiveEntry)> = entries.iter().enumerate().collect();
    plan_ordered(&ordered, case_insensitive)
}

/// [`plan`] with each member's position in the archive's full listing. Extraction passes the
/// original index so `KeepFirst` / `KeepLast` can leave out identical-name duplicates by archive
/// order, however parallel decoder workers schedule them.
pub(crate) fn plan_ordered(entries: &[(usize, &ArchiveEntry)], case_insensitive: bool) -> Vec<CaseConflict> {
    // key -> (entries at that exact destination, earliest child that needs it as a directory)
    let mut buckets: HashMap<String, Vec<ConflictEntry>> = HashMap::new();
    let mut order_of_key: Vec<String> = Vec::new();
    let mut implicit_dir: HashMap<String, (usize, String, PathBuf)> = HashMap::new();

    for &(ix, e) in entries {
        if e.is_link {
            continue;
        }
        let Ok(Some(rel)) = sanitize(&e.path) else { continue };
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        if parts.is_empty() {
            continue;
        }
        // every strict ancestor of a member is a directory the extraction needs
        let mut anc = String::new();
        let mut anc_path = PathBuf::new();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                anc.push('/');
            }
            anc.push_str(part);
            anc_path.push(part);
            if i + 1 < parts.len() {
                let folded = if case_insensitive { anc.to_lowercase() } else { anc.clone() };
                implicit_dir.entry(folded).or_insert_with(|| (ix, anc.clone(), anc_path.clone()));
            }
        }
        let dest = parts.join("/");
        let key = if case_insensitive { dest.to_lowercase() } else { dest.clone() };
        if !buckets.contains_key(&key) {
            order_of_key.push(key.clone());
        }
        buckets.entry(key).or_default().push(ConflictEntry {
            path: e.path.clone(),
            dest,
            size: e.size,
            is_dir: e.is_dir,
            modified_ms: e.modified_ms,
            rel,
            order: ix,
        });
    }

    let mut out = Vec::new();
    for key in order_of_key {
        let mut members = buckets.remove(&key).unwrap_or_default();
        if members.is_empty() {
            continue;
        }
        if !members.iter().any(|m| m.is_dir)
            && let Some((order, dest, rel)) = implicit_dir.get(&key)
        {
            members.push(ConflictEntry {
                path: format!("{dest}/"),
                dest: dest.clone(),
                size: 0,
                is_dir: true,
                modified_ms: 0,
                rel: rel.clone(),
                order: *order,
            });
        }
        // no collision: one entry (also an implicit directory alone is no member), or only folders
        if members.len() < 2 || members.iter().all(|m| m.is_dir) {
            continue;
        }
        members.sort_by_key(|m| m.order);
        out.push(CaseConflict { name: key, entries: members });
    }
    // archive-like order: the first member listed decides where a group appears
    out.sort_by_key(|c| c.entries.iter().map(|e| e.order).min().unwrap_or(usize::MAX));
    out
}

/// The entries extraction leaves out for `choice`.
///
/// Kept apart from the public options so existing callers (including the macOS crate) keep the
/// same `Options` shape and behavior. Cheap to clone; the choice is fixed when the filter is
/// built, so the extraction workers never race over which duplicate "arrived first".
#[derive(Debug, Clone, Default)]
pub(crate) struct CollisionFilter {
    /// Exact `(relative path, is directory)` entries to leave out entirely.
    skip: Arc<HashSet<MemberKey>>,
    /// Directory keys (folded on case-insensitive destinations, exact spelling on case-sensitive
    /// ones) that lost to a file: every child below them is left out too.
    skip_dirs: Arc<HashSet<String>>,
    /// Archive positions left out among identical `(path, is directory)` duplicates; the kept
    /// position is the first or last by archive order, never by worker arrival.
    skip_orders: Arc<HashSet<usize>>,
    /// The destination's case rule, the same one `plan` used to build `skip_dirs`.
    case_insensitive: bool,
    /// Files that meet a folder at the same name under KeepBoth: the folder keeps the bare name,
    /// so extraction gives each such file a numbered name instead of colliding with the folder.
    rename_files: Arc<HashSet<MemberKey>>,
}

impl CollisionFilter {
    pub(crate) fn for_choice(conflicts: &[CaseConflict], choice: CollisionChoice, case_insensitive: bool) -> Self {
        if choice == CollisionChoice::KeepBoth {
            let mut rename_files = HashSet::new();
            for c in conflicts {
                if c.entries.iter().any(|e| e.is_dir) {
                    for e in c.entries.iter().filter(|e| !e.is_dir) {
                        rename_files.insert(e.key());
                    }
                }
            }
            return Self { case_insensitive, rename_files: Arc::new(rename_files), ..Self::default() };
        }
        let mut skip = HashSet::new();
        let mut skip_dirs = HashSet::new();
        let mut skip_orders = HashSet::new();
        for c in conflicts {
            let entries = &c.entries;
            let Some(winner) = (match choice {
                CollisionChoice::KeepFirst => entries.first(),
                CollisionChoice::KeepLast => entries.last(),
                CollisionChoice::KeepBoth => None,
            }) else {
                continue;
            };
            if winner.is_dir {
                // Folders merge. A file that has the folder's name leaves; the folders stay.
                for e in entries.iter().filter(|e| !e.is_dir) {
                    skip.insert(e.key());
                }
                continue;
            }
            let winner_key = winner.key();
            for e in entries {
                if e.is_dir {
                    skip.insert(e.key());
                    // Folded: a child may spell the folder with another case.
                    skip_dirs.insert(c.name.clone());
                } else if e.key() == winner_key {
                    // Identical names: keep exactly the chosen archive position. Different
                    // spellings are handled by `skip` above and need no arrival state.
                    if e.order != winner.order {
                        skip_orders.insert(e.order);
                    }
                } else {
                    skip.insert(e.key());
                }
            }
        }
        Self {
            skip: Arc::new(skip),
            skip_dirs: Arc::new(skip_dirs),
            skip_orders: Arc::new(skip_orders),
            case_insensitive,
            rename_files: Arc::new(HashSet::new()),
        }
    }

    /// Whether a file at `rel` meets a folder at its name and so takes a numbered name under
    /// KeepBoth (the folder keeps the bare name, as it did before issue 5103).
    pub(crate) fn file_yields_name(&self, rel: &Path) -> bool {
        if self.rename_files.is_empty() {
            return false;
        }
        self.rename_files.contains(&member_key(rel, false))
    }

    /// Whether extraction writes the member at `rel` (`is_dir` for a directory entry).
    /// `order` is its position in the archive listing (needed for identical-name duplicates);
    /// formats that are not preflighted pass `None` and only use the name-based sets.
    pub(crate) fn admits(&self, rel: &Path, is_dir: bool, order: Option<usize>) -> bool {
        if !self.skip_dirs.is_empty() {
            // strict ancestors only; the entry's own key is checked below
            let parts: Vec<_> = rel.components().collect();
            let mut anc = String::new();
            for (i, part) in parts.iter().enumerate() {
                if i + 1 == parts.len() {
                    break;
                }
                if i > 0 {
                    anc.push('/');
                }
                anc.push_str(&part.as_os_str().to_string_lossy());
                // `skip_dirs` holds the same keys `plan` made: folded on a case-insensitive
                // destination, exact spelling on a case-sensitive one (issue 5103).
                let dropped = if self.case_insensitive {
                    self.skip_dirs.contains(&anc.to_lowercase())
                } else {
                    self.skip_dirs.contains(anc.as_str())
                };
                if dropped {
                    return false;
                }
            }
        }
        let key = member_key(rel, is_dir);
        if self.skip.contains(&key) {
            return false;
        }
        if order.is_some_and(|o| self.skip_orders.contains(&o)) {
            return false;
        }
        true
    }
}

fn member_key(rel: &Path, is_dir: bool) -> MemberKey {
    (rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"), is_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent(path: &str, is_dir: bool) -> ArchiveEntry {
        ArchiveEntry { path: path.into(), size: if is_dir { 0 } else { 4 }, packed: 0, is_dir, modified_ms: 0, encrypted: false, is_link: false }
    }

    fn paths(c: &CaseConflict) -> Vec<&str> {
        c.entries.iter().map(|e| e.path.as_str()).collect()
    }

    fn admits(f: &CollisionFilter, p: &str, dir: bool) -> bool {
        f.admits(Path::new(p), dir, None)
    }

    fn admits_at(f: &CollisionFilter, order: usize, p: &str, dir: bool) -> bool {
        f.admits(Path::new(p), dir, Some(order))
    }

    #[test]
    fn case_only_files_collide_and_each_choice_leaves_the_chosen_one() {
        let entries = [ent("icons/appimage.ico", false), ent("icons/Appimage.ico", false)];
        let plan = plan(&entries, true);
        assert_eq!(plan.len(), 1);
        assert_eq!(paths(&plan[0]), ["icons/appimage.ico", "icons/Appimage.ico"]);
        assert_eq!(plan[0].name, "icons/appimage.ico");

        let both = CollisionFilter::for_choice(&plan, CollisionChoice::KeepBoth, true);
        assert!(admits(&both, "icons/appimage.ico", false) && admits(&both, "icons/Appimage.ico", false));

        let first = CollisionFilter::for_choice(&plan, CollisionChoice::KeepFirst, true);
        assert!(admits(&first, "icons/appimage.ico", false));
        assert!(!admits(&first, "icons/Appimage.ico", false));

        let last = CollisionFilter::for_choice(&plan, CollisionChoice::KeepLast, true);
        assert!(!admits(&last, "icons/appimage.ico", false));
        assert!(admits(&last, "icons/Appimage.ico", false));
    }

    #[test]
    fn separators_trailing_characters_and_unicode_case_fold_like_extraction() {
        let entries = [
            ent(r"icons\appimage.ico", false),
            ent("icons/Appimage.ico", false),
            ent("rapor.", false),
            ent("RAPOR_", false),
            ent("Café/CAFÉ.TXT", false),
            ent("café/café.txt", false),
        ];
        let plan = plan(&entries, true);
        let names: Vec<Vec<&str>> = plan.iter().map(paths).collect();
        assert!(names.contains(&vec!["Café/CAFÉ.TXT", "café/café.txt"]), "{names:?}");
        // (a backslash parts folders on every system: archives made on Windows are written that way)
        assert!(names.contains(&vec![r"icons\appimage.ico", "icons/Appimage.ico"]), "{names:?}");
        // (only Windows drops a dot at the end of a name)
        #[cfg(windows)]
        assert!(names.contains(&vec!["rapor.", "RAPOR_"]), "{names:?}");
        assert_eq!(plan.len(), if cfg!(windows) { 3 } else { 2 });
    }

    #[test]
    fn a_file_against_a_folder_or_its_child_is_a_collision() {
        let entries = [
            ent("icons/Appimage.ico", false),
            ent("icons/Appimage.ico/", true),
            ent("icons/Appimage.ico/x.txt", false),
        ];
        let plan = plan(&entries, true);
        let group = plan.iter().find(|c| c.name == "icons/appimage.ico").expect("file and folder collide");
        assert_eq!(paths(group), ["icons/Appimage.ico", "icons/Appimage.ico/"]);

        let first = CollisionFilter::for_choice(&plan, CollisionChoice::KeepFirst, true);
        assert!(admits(&first, "icons/Appimage.ico", false));
        assert!(!admits(&first, "icons/Appimage.ico", true));
        assert!(!admits(&first, "icons/Appimage.ico/x.txt", false), "children cannot live under the kept file");

        let last = CollisionFilter::for_choice(&plan, CollisionChoice::KeepLast, true);
        assert!(!admits(&last, "icons/Appimage.ico", false));
        assert!(admits(&last, "icons/Appimage.ico", true));
        assert!(admits(&last, "icons/Appimage.ico/x.txt", false));
    }

    #[test]
    fn an_implicit_folder_from_a_child_collides_with_a_file_of_that_name() {
        // ZIPs often omit folder entries: foo/bar.txt needs foo to be a folder
        let entries = [ent("foo", false), ent("foo/bar.txt", false)];
        let conflicts = plan(&entries, true);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(paths(&conflicts[0]), ["foo", "foo/"]);
        let first = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepFirst, true);
        assert!(admits(&first, "foo", false));
        assert!(!admits(&first, "foo/bar.txt", false));
        let last = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepLast, true);
        assert!(!admits(&last, "foo", false));
        assert!(admits(&last, "foo/bar.txt", false));
        // differing case on the child still lies under the kept folder, or below the dropped one
        let mixed = [ent("FOO", false), ent("foo/bar.txt", false)];
        let mixed_plan = plan(&mixed, true);
        let keep_file = CollisionFilter::for_choice(&mixed_plan, CollisionChoice::KeepFirst, true);
        assert!(admits(&keep_file, "FOO", false));
        assert!(!admits(&keep_file, "foo/bar.txt", false));
        let keep_dir = CollisionFilter::for_choice(&mixed_plan, CollisionChoice::KeepLast, true);
        assert!(!admits(&keep_dir, "FOO", false));
        assert!(admits(&keep_dir, "foo/bar.txt", false));
    }

    #[test]
    fn exact_duplicates_collide_and_one_copy_stays_when_one_is_chosen() {
        let entries = [ent("same.txt", false), ent("same.txt", false), ent("a.txt", false)];
        let plan = plan(&entries, true);
        assert_eq!(plan.len(), 1);
        assert_eq!(paths(&plan[0]), ["same.txt", "same.txt"]);

        let both = CollisionFilter::for_choice(&plan, CollisionChoice::KeepBoth, true);
        assert!(admits(&both, "same.txt", false) && admits(&both, "same.txt", false));
        assert!(admits(&both, "a.txt", false));

        let first = CollisionFilter::for_choice(&plan, CollisionChoice::KeepFirst, true);
        assert!(admits_at(&first, 0, "same.txt", false));
        assert!(!admits_at(&first, 1, "same.txt", false));
        assert!(admits(&first, "a.txt", false));

        let last = CollisionFilter::for_choice(&plan, CollisionChoice::KeepLast, true);
        // Arrival order must not matter: the filter decides by archive order before extraction.
        assert!(!admits_at(&last, 0, "same.txt", false));
        assert!(admits_at(&last, 1, "same.txt", false));
        assert!(admits(&last, "a.txt", false));
    }

    #[test]
    fn identical_duplicates_choose_first_or_last_by_archive_order_not_arrival() {
        let entries = [ent("same.txt", false), ent("same.txt", false), ent("same.txt", false), ent("other.txt", false)];
        let conflicts = plan(&entries, true);
        assert_eq!(conflicts[0].entries.iter().map(|e| e.order).collect::<Vec<_>>(), [0, 1, 2]);

        let first = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepFirst, true);
        for order in [2, 0, 1] {
            assert_eq!(admits_at(&first, order, "same.txt", false), order == 0, "arrival {order}");
        }
        assert!(admits_at(&first, 3, "other.txt", false));

        let last = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepLast, true);
        for order in [0, 2, 1] {
            assert_eq!(admits_at(&last, order, "same.txt", false), order == 2, "arrival {order}");
        }
        assert!(admits_at(&last, 3, "other.txt", false));

        // Collisions share a folded name; each keeps its own archive position.
        let mixed = [ent("Same.txt", false), ent("same.txt", false), ent("SAME.TXT", false)];
        let plan = plan(&mixed, true);
        let first = CollisionFilter::for_choice(&plan, CollisionChoice::KeepFirst, true);
        assert_eq!([0, 1, 2].map(|order| admits_at(&first, order, &mixed[order].path, false)), [true, false, false]);
        let last = CollisionFilter::for_choice(&plan, CollisionChoice::KeepLast, true);
        assert_eq!([2, 0, 1].map(|order| admits_at(&last, order, &mixed[order].path, false)), [true, false, false]);
    }

    #[test]
    fn unique_names_and_plain_folders_keep_extracting_everything() {
        let entries = [ent("icons/appimage.ico", false), ent("photos/", true), ent("Photos/", true), ent("photos/a.jpg", false), ent("Photos/b.jpg", false), ent("readme.txt", false)];
        let plan = plan(&entries, true);
        assert!(plan.is_empty(), "{plan:?}");
        for choice in [CollisionChoice::KeepBoth, CollisionChoice::KeepFirst, CollisionChoice::KeepLast] {
            let f = CollisionFilter::for_choice(&plan, choice, true);
            for e in &entries {
                assert!(admits(&f, &e.path, e.is_dir), "{choice:?} {}", e.path);
            }
        }
    }

    #[test]
    fn parallel_rar_decoder_keeps_the_chosen_identical_duplicate_by_archive_order() {
        use crate::rar::fixture::{Item, volume};
        let base = std::env::temp_dir().join(format!("rf-collision-rar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("dupes.rar");
        let bytes = volume(&[Item::File("same.txt", b"FIRST"), Item::File("same.txt", b"SECOND")], 0, false);
        std::fs::write(&path, bytes).unwrap();
        let entries = crate::list_with(&path, &crate::Options::default()).unwrap();
        assert_eq!(entries.iter().filter(|e| e.path == "same.txt").count(), 2, "{entries:?}");
        let conflicts = plan(&entries, true);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].entries.iter().map(|e| e.order).collect::<Vec<_>>(), [0, 1]);

        for (i, (choice, want)) in [
            (CollisionChoice::KeepFirst, &b"FIRST"[..]),
            (CollisionChoice::KeepLast, &b"SECOND"[..]),
        ]
        .into_iter()
        .enumerate()
        {
            let filter = CollisionFilter::for_choice(&conflicts, choice, true);
            let out = base.join(format!("out{i}"));
            let mut progress = |_| {};
            let never = || false;
            crate::extract_with_plan(&path, &out, &crate::Options::default(), &filter, &mut progress, &never).unwrap();
            assert_eq!(std::fs::read(out.join("same.txt")).unwrap(), want, "{choice:?}");
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1, "{choice:?}: one copy only");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_case_sensitive_destination_keeps_case_only_names_but_not_exact_duplicates() {
        let entries = [ent("icons/appimage.ico", false), ent("icons/Appimage.ico", false), ent("same.txt", false), ent("same.txt", false)];
        let plan = plan(&entries, false);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].name, "same.txt");
        let both = CollisionFilter::for_choice(&plan, CollisionChoice::KeepBoth, false);
        for p in ["icons/appimage.ico", "icons/Appimage.ico", "same.txt"] {
            assert!(admits(&both, p, false), "{p}");
        }
    }

    #[test]
    fn a_dropped_folder_filters_children_with_the_destination_case_rule() {
        // Case-sensitive: `skip_dirs` keeps the planner's exact spelling. A mixed-case folder
        // that loses to its file drops its own children, while a differently cased folder stays.
        let entries = [ent("Foo", false), ent("Foo/child.txt", false), ent("foo/other.txt", false)];
        let conflicts = plan(&entries, false);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].name, "Foo");
        assert_eq!(paths(&conflicts[0]), ["Foo", "Foo/"]);

        let first = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepFirst, false);
        assert!(admits_at(&first, 0, "Foo", false));
        assert!(!admits_at(&first, 1, "Foo/child.txt", false), "child must leave with the dropped mixed-case folder");
        assert!(admits_at(&first, 2, "foo/other.txt", false), "a different-case folder is not folded on a case-sensitive host");
        let last = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepLast, false);
        assert!(!admits_at(&last, 0, "Foo", false));
        assert!(admits_at(&last, 1, "Foo/child.txt", false));
        assert!(admits_at(&last, 2, "foo/other.txt", false));

        // Case-insensitive: both child spellings fold to the same dropped folder.
        let conflicts = plan(&entries, true);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        let first = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepFirst, true);
        assert!(admits_at(&first, 0, "Foo", false));
        assert!(!admits_at(&first, 1, "Foo/child.txt", false));
        assert!(!admits_at(&first, 2, "foo/other.txt", false));
        let last = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepLast, true);
        assert!(!admits_at(&last, 0, "Foo", false));
        assert!(admits_at(&last, 1, "Foo/child.txt", false));
        assert!(admits_at(&last, 2, "foo/other.txt", false));
    }

    #[test]
    fn symlink_entries_are_not_part_of_name_collisions() {
        let mut link = ent("icons/Appimage.ico", false);
        link.is_link = true;
        let entries = [ent("icons/appimage.ico", false), link];
        let plan = plan(&entries, true);
        assert!(plan.is_empty(), "{plan:?}");
    }

    #[test]
    fn keep_both_gives_a_file_that_meets_a_folder_the_numbered_name() {
        // Explicit folder whose name folds with the file's.
        let entries = [
            ent("icons/Appimage.ico", false),
            ent("icons/appimage.ico/", true),
            ent("icons/appimage.ico/child.txt", false),
        ];
        let conflicts = plan(&entries, true);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        let both = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepBoth, true);
        assert!(admits(&both, "icons/Appimage.ico", false));
        assert!(admits(&both, "icons/appimage.ico", true));
        assert!(admits(&both, "icons/appimage.ico/child.txt", false));
        assert!(both.file_yields_name(Path::new("icons/Appimage.ico")));
        assert!(!both.file_yields_name(Path::new("icons/appimage.ico/child.txt")));

        // Implicit folder made by a child: the file also yields the bare name.
        let entries = [ent("Foo", false), ent("foo/bar.txt", false), ent("other.txt", false)];
        let conflicts = plan(&entries, true);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        let both = CollisionFilter::for_choice(&conflicts, CollisionChoice::KeepBoth, true);
        assert!(both.file_yields_name(Path::new("Foo")));
        assert!(!both.file_yields_name(Path::new("foo/bar.txt")));
        assert!(!both.file_yields_name(Path::new("other.txt")));

        // Choosing a side still drops the other; only KeepBoth has to number the file.
        for choice in [CollisionChoice::KeepFirst, CollisionChoice::KeepLast] {
            let filter = CollisionFilter::for_choice(&conflicts, choice, true);
            assert!(!filter.file_yields_name(Path::new("Foo")), "{choice:?}");
        }
    }
}
