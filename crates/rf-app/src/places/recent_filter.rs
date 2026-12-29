//! Home's Recent is fed by several sources. Use the same rule for each, without changing any folder or OS history.

use std::path::Path;

/// Keep the order of the original list. A paused extension can be switched on again without typing it.
#[derive(Default)]
pub(crate) struct Rules {
    pub(crate) entries: Vec<(String, bool)>,
}

impl Rules {
    pub(crate) fn read(extensions: &str, paused: &[String]) -> Self {
        let mut rules = Self::default();
        rules.add(extensions);
        for (ext, on) in &mut rules.entries {
            *on = !paused.contains(ext);
        }
        rules
    }

    pub(crate) fn values(&self) -> (String, Vec<String>) {
        let all = self.entries.iter().map(|(ext, _)| ext.as_str()).collect::<Vec<_>>().join(";");
        let paused = self.entries.iter().filter(|(_, on)| !on).map(|(ext, _)| ext.clone()).collect();
        (all, paused)
    }

    pub(crate) fn add(&mut self, normalized: &str) {
        for ext in normalized.split(';').map(|e| e.trim().to_lowercase()) {
            if ext.starts_with('.') && ext.len() > 1 && !self.entries.iter().any(|(e, _)| *e == ext) {
                self.entries.push((ext, true));
            }
        }
    }

    pub(crate) fn set_active(&mut self, ext: &str, active: bool) {
        if let Some((_, on)) = self.entries.iter_mut().find(|(e, _)| e == ext) {
            *on = active;
        }
    }

    pub(crate) fn remove(&mut self, ext: &str) {
        self.entries.retain(|(e, _)| e != ext);
    }

    // Pausing .sc.lock cannot show those files while .lock is still active.
    pub(crate) fn covered_by(&self, ext: &str) -> Option<&str> {
        self.entries.iter().find(|(other, on)| *on && ext != other && ext.ends_with(other)).map(|(other, _)| other.as_str())
    }
}

#[derive(Default, PartialEq, Eq)]
pub(super) struct RecentFilter(Vec<String>);

impl RecentFilter {
    pub(super) fn new(enabled: bool, extensions: &str, paused: &[String]) -> Self {
        if !enabled {
            return Self::default();
        }
        Self(Rules::read(extensions, paused).entries.into_iter().filter_map(|(ext, on)| on.then_some(ext)).collect())
    }

    pub(super) fn excludes(&self, path: &Path, is_dir: bool) -> bool {
        if is_dir || self.0.is_empty() {
            return false;
        }
        let Some(name) = path.file_name() else { return false };
        let name = name.to_string_lossy().to_lowercase();
        // Include the dot in the match: .lock must not hide a file called clock. Also allow .sc.lock alone.
        self.0.iter().any(|ext| name.ends_with(ext))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_file_suffixes_are_hidden() {
        let filter = RecentFilter::new(true, ".LOCK;.tmp", &[]);
        for name in [".~drawing.sc.lock", ".lock", "file.LoCk", "drawing.TMP"] {
            assert!(filter.excludes(Path::new(name), false), "{name}");
        }
        for name in ["drawing.sc", "drawing.lock.zip", "clock", "file.locked", "a.tmp.pdf", "parts.stl", "download.zip"] {
            assert!(!filter.excludes(Path::new(name), false), "{name}");
        }
        assert!(!filter.excludes(Path::new("folder.lock"), true));
    }

    #[test]
    fn a_compound_suffix_can_target_just_one_application() {
        let filter = RecentFilter::new(true, ".sc.lock", &[]);
        assert!(filter.excludes(Path::new(".~model.SC.LOCK"), false));
        assert!(!filter.excludes(Path::new("Cargo.lock"), false));
    }

    #[test]
    fn off_and_empty_lists_keep_every_file() {
        for filter in [RecentFilter::default(), RecentFilter::new(false, ".lock", &[]), RecentFilter::new(true, "", &[]), RecentFilter::new(true, ";;.;", &[])] {
            assert!(!filter.excludes(Path::new("example.lock"), false));
        }
    }

    #[test]
    fn pausing_one_rule_survives_saving_without_reordering_the_list() {
        let mut rules = Rules::read(".lock;.bak;.txt", &[]);
        rules.set_active(".bak", false);
        rules.add(".BAK;.pdf");
        let (saved, paused) = rules.values();
        assert_eq!(saved, ".lock;.bak;.txt;.pdf");
        assert_eq!(paused, [".bak"]);
        let filter = RecentFilter::new(true, &saved, &paused);
        assert!(filter.excludes(Path::new("x.lock"), false));
        assert!(!filter.excludes(Path::new("x.BAK"), false));
        assert!(filter.excludes(Path::new("x.pdf"), false));
        assert!(!RecentFilter::new(false, &saved, &paused).excludes(Path::new("x.lock"), false));
        let mut loaded = Rules::read(&saved, &paused);
        loaded.set_active(".bak", true);
        assert!(loaded.values().1.is_empty());
    }

    #[test]
    fn removing_a_paused_entry_and_adding_it_again_starts_fresh() {
        let mut rules = Rules::read(".lock;.bak", &[".bak".into()]);
        rules.remove(".bak");
        assert_eq!(rules.values(), (".lock".into(), vec![]));
        rules.add(".bak");
        assert_eq!(rules.values(), (".lock;.bak".into(), vec![]));
        rules.remove(".lock");
        rules.remove(".bak");
        assert_eq!(rules.values(), (String::new(), vec![]));
    }

    #[test]
    fn a_paused_compound_extension_can_still_be_covered_by_a_broader_rule() {
        let mut rules = Rules::read(".lock;.sc.lock", &[".sc.lock".into()]);
        assert_eq!(rules.covered_by(".sc.lock"), Some(".lock"));
        rules.set_active(".lock", false);
        assert_eq!(rules.covered_by(".sc.lock"), None);
        let (exts, paused) = rules.values();
        assert!(!RecentFilter::new(true, &exts, &paused).excludes(Path::new("x.sc.lock"), false));
        rules.set_active(".sc.lock", true);
        let (exts, paused) = rules.values();
        let filter = RecentFilter::new(true, &exts, &paused);
        assert!(filter.excludes(Path::new("x.sc.lock"), false));
        assert!(!filter.excludes(Path::new("x.lock"), false));
    }
}
