//! Open/Save shortcuts. The ordinary entry filter keeps .lnk candidates because a shortcut may open a folder (issue 1298).
//! Only the listing knows their paths. Read the links off the UI thread and reuse their targets across file type changes.

use super::{Context, Entry, Filter, FolderView, HashMap, Path, PathBuf, Task};
#[cfg(windows)]
use gpui::AppContext;
use rf_core::entry::matches_patterns;

#[derive(Default)]
pub(super) struct Targets {
    by_path: HashMap<PathBuf, Option<(PathBuf, bool)>>,
    read: Option<Task<()>>,
}

fn restricted(filter: &Filter) -> bool {
    cfg!(windows) && !filter.folders_only && !filter.patterns.is_empty()
        && !filter.patterns.split(';').any(|p| matches!(p.trim(), "*" | "*.*") || p.trim().eq_ignore_ascii_case("*.lnk"))
}

fn matches_link(patterns: &str, name: &str, target: Option<&(PathBuf, bool)>) -> bool {
    // A caller can also ask for .lnk files themselves.
    let explicit = patterns.split(';').any(|p| {
        p.trim().rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("lnk")) && matches_patterns(p, name)
    });
    explicit || target.is_some_and(|(path, folder)| {
        *folder || path.file_name().is_some_and(|name| matches_patterns(patterns, &name.to_string_lossy()))
    })
}

impl Targets {
    pub(super) fn active(&self) -> bool {
        self.read.is_some()
    }

    fn keeps(&self, e: &Entry, filter: &Filter, path: impl FnOnce() -> Option<PathBuf>) -> bool {
        if !self.active() || &*e.ext != "lnk" || e.is_cloud_placeholder() || !restricted(filter) {
            return true;
        }
        match path() {
            Some(p) => self.matches(&p, &e.name, &filter.patterns),
            None => matches_link(&filter.patterns, &e.name, None),
        }
    }

    fn matches(&self, path: &Path, name: &str, patterns: &str) -> bool {
        matches_link(patterns, name, self.by_path.get(path).and_then(Option::as_ref))
    }

    #[cfg(any(windows, test))]
    fn retain_paths(&mut self, links: &[PathBuf]) {
        let paths: std::collections::HashSet<&Path> = links.iter().map(PathBuf::as_path).collect();
        self.by_path.retain(|path, _| paths.contains(path.as_path()));
    }
}

impl FolderView {
    pub(super) fn keeps_picker_link(&self, i: u32, e: &Entry, filter: &Filter) -> bool {
        self.picker_links.keeps(e, filter, || self.parent_of(i).map(|dir| dir.join(&*e.name)))
    }

    /// The name box may still suggest a shortcut which the chosen type has just hidden.
    #[cfg(windows)]
    pub(crate) fn hides_picker_link(&self, path: &Path) -> bool {
        if !super::is_lnk(path) || !restricted(&self.filter) {
            return false;
        }
        self.picker_links.by_path.contains_key(path) && path.file_name().is_some_and(|name| {
            !self.picker_links.matches(path, &name.to_string_lossy(), &self.filter.patterns)
        })
    }

    pub(super) fn read_picker_links(&mut self, cx: &mut Context<Self>) {
        // Dropping the old task also drops its reply. Keep the targets of shortcuts still in this
        // listing by path, not by index, until the new read arrives (PR 7663).
        self.picker_links.read = None;
        #[cfg(windows)]
        if restricted(&self.filter) {
            let links: Vec<_> = self.entries.iter().enumerate()
                .filter(|(_, e)| &*e.ext == "lnk" && !e.is_cloud_placeholder())
                .filter_map(|(i, e)| self.parent_of(i as u32).map(|dir| dir.join(&*e.name)))
                .collect();
            self.picker_links.retain_paths(&links);
            if links.is_empty() {
                return;
            }
            self.picker_links.read = Some(cx.spawn(async move |this, cx| {
                let targets = cx.background_spawn(async move {
                    links.into_iter().map(|path| {
                        let target = rf_win::shortcut::filter_target(&path);
                        (path, target)
                    }).collect()
                }).await;
                let _ = this.update(cx, |view, cx| {
                    view.picker_links.by_path = targets;
                    view.rebuild_visible();
                    cx.notify();
                });
            }));
            return;
        }
        self.picker_links.by_path.clear();
    }
}

/// A side column is already read on a background thread.
pub(super) fn filter_column(entries: &mut Vec<Entry>, dir: &Path, filter: &Filter) {
    #[cfg(windows)]
    if restricted(filter) {
        entries.retain(|e| {
            if &*e.ext != "lnk" || e.is_cloud_placeholder() {
                return true;
            }
            let target = rf_win::shortcut::filter_target(&dir.join(&*e.name));
            matches_link(&filter.patterns, &e.name, target.as_ref())
        });
    }
}

#[cfg(all(windows, test))]
mod tests {
    use super::{Entry, Filter, PathBuf, filter_column, matches_link, restricted};
    use rf_core::entry::EntryKind;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, 0, 0, 0)
    }

    #[test]
    fn changing_type_matches_the_target_and_keeps_folder_links() {
        let link = file("notes.txt.lnk");
        let target = (PathBuf::from(r"C:\work\Project.HAS"), false);
        let folder = (PathBuf::from(r"C:\work\Reports.txt"), true);
        assert!(matches_link("*.has", &link.name, Some(&target)));
        assert!(matches_link("*.txt; Pro?ect.has", &link.name, Some(&target)));
        assert!(!matches_link("*.txt", &link.name, Some(&target)));
        assert!(!matches_link("notes*", &link.name, Some(&target)));
        assert!(matches_link("*.has", &link.name, Some(&folder)));
        assert!(!matches_link("*.has", &link.name, None));
        assert!(matches_link("*.lnk", &link.name, None));
    }

    #[test]
    fn unrestricted_and_folder_pickers_do_not_read_shortcuts() {
        for patterns in ["", "*", "*.*", "*.txt; *.*", "*.LNK"] {
            assert!(!restricted(&Filter { patterns: patterns.into(), ..Default::default() }));
        }
        assert!(!restricted(&Filter { patterns: "*.txt".into(), folders_only: true, ..Default::default() }));
    }

    #[test]
    fn a_column_filters_real_shortcuts_by_the_target_recorded_in_each_link() {
        let dir = std::env::temp_dir().join(format!("rf-picker-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Projects.txt")).unwrap();
        std::fs::write(dir.join("Book.XLSX"), b"").unwrap();
        std::fs::write(dir.join("Other.txt"), b"").unwrap();
        for (name, target) in [("folder.lnk", "Projects.txt"), ("book.lnk", "Book.XLSX"), ("other.xlsx.lnk", "Other.txt")] {
            rf_win::shortcut::create(&dir.join(name), &dir.join(target)).unwrap();
        }
        rf_win::shortcut::create_for_item(&dir.join("this-pc.lnk"), "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").unwrap();
        // Double-click or the name box must browse the pathless folder rather than choose it as a file.
        let this_pc = super::super::picker_shortcut_location(&dir.join("this-pc.lnk"));
        assert!(matches!(this_pc, Some(rf_core::Location::Shell { parsing, .. }) if parsing.eq_ignore_ascii_case(rf_win::shellfolder::THIS_PC)));
        let folder = super::super::picker_shortcut_location(&dir.join("folder.lnk"));
        let Some(rf_core::Location::Path(path)) = folder else { panic!("expected a filesystem folder, got {folder:?}") };
        // IShellLink can return a different spelling of the same Windows path (e.g. the casing of the temp directory).
        // Compare the actual directories, while still requiring a filesystem folder and a valid target.
        assert_eq!(path.canonicalize().unwrap(), dir.join("Projects.txt").canonicalize().unwrap());
        assert!(super::super::picker_shortcut_location(&dir.join("book.lnk")).is_none());
        std::fs::write(dir.join("broken.lnk"), b"invalid").unwrap();
        let mut entries = vec![file("folder.lnk"), file("book.lnk"), file("other.xlsx.lnk"), file("this-pc.lnk"), file("broken.lnk")];
        filter_column(&mut entries, &dir, &Filter { patterns: "*.xlsx".into(), ..Default::default() });
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(entries.iter().map(|e| &*e.name).collect::<Vec<_>>(), ["folder.lnk", "book.lnk", "this-pc.lnk"]);
    }
}

#[cfg(test)]
mod cache_tests {
    use super::{PathBuf, Targets};

    #[test]
    fn a_reload_keeps_the_targets_of_the_same_paths_while_the_read_runs() {
        let folder = PathBuf::from("work/folder.lnk");
        let book = PathBuf::from("work/book.lnk");
        let gone = PathBuf::from("work/gone.lnk");
        let new = PathBuf::from("work/another.lnk");
        let mut targets = Targets::default();
        targets.by_path.insert(folder.clone(), Some((PathBuf::from("Reports"), true)));
        targets.by_path.insert(book.clone(), Some((PathBuf::from("Book.xlsx"), false)));
        targets.by_path.insert(gone.clone(), Some((PathBuf::from("Gone.xlsx"), false)));

        // A new row shifts indices and the deleted shortcut must not keep its old target.
        targets.retain_paths(&[new.clone(), book.clone(), folder.clone()]);
        assert!(targets.matches(&folder, "folder.lnk", "*.txt"));
        assert!(targets.matches(&book, "book.lnk", "*.xlsx"));
        assert!(!targets.matches(&book, "book.lnk", "*.txt"));
        assert!(!targets.matches(&new, "another.lnk", "*.xlsx"));
        assert!(!targets.by_path.contains_key(&gone));

        // A fresh result may change the target at the same name.
        targets.by_path.insert(book.clone(), Some((PathBuf::from("Other.txt"), false)));
        assert!(!targets.matches(&book, "book.lnk", "*.xlsx"));
        assert!(targets.matches(&book, "book.lnk", "*.txt"));
    }
}
