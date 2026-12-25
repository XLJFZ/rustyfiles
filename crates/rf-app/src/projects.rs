//! Projects: sets of pinned folders and folder groups under names of the user's own, one shown at a time (Settings › Appearance ›
//! Sidebar sections, off by default). The heading of the pinned folders names the open project and is where another is chosen
//! (`workspace/projects_view.rs`).
//!
//! The open project's folders are `Settings::pinned` and `Settings::sidebar_groups` themselves, so pinning, dragging, renaming on the
//! disk and everything else that knows those two works in a project as without one. Opening another puts them away under the name they
//! belong to and brings the other's.

use std::path::{Path, PathBuf};

use crate::settings::{Project, Settings};

/// Opens the project `name`; `None`: the pinned folders that belong to no project.
pub fn open(s: &mut Settings, name: Option<&str>) {
    if s.project_open.as_deref() == name || name.is_some_and(|n| find(s, n).is_none()) {
        return;
    }
    put_away(s);
    match name.and_then(|n| find(s, n)) {
        Some(i) => {
            s.pinned = Some(std::mem::take(&mut s.projects[i].pinned));
            s.sidebar_groups = std::mem::take(&mut s.projects[i].groups);
            s.project_open = Some(s.projects[i].name.clone());
        }
        None => {
            s.pinned = s.projects_outside_pinned.take();
            s.sidebar_groups = std::mem::take(&mut s.projects_outside_groups);
            s.project_open = None;
        }
    }
}

/// The folders shown now go to the project they are of.
fn put_away(s: &mut Settings) {
    let (pinned, groups) = (s.pinned.take(), std::mem::take(&mut s.sidebar_groups));
    match s.project_open.take().and_then(|n| find(s, &n)) {
        Some(i) => {
            s.projects[i].pinned = pinned.unwrap_or_default();
            s.projects[i].groups = groups;
        }
        None => {
            s.projects_outside_pinned = pinned;
            s.projects_outside_groups = groups;
        }
    }
}

fn find(s: &Settings, name: &str) -> Option<usize> {
    s.projects.iter().position(|p| p.name == name)
}

/// Makes a project called `name` (with a number when the name is taken) holding `folder`, and opens it.
pub fn add(s: &mut Settings, name: &str, folder: Option<PathBuf>) {
    let name = free_name(s, name, None);
    let color = crate::tags::COLORS[s.projects.len() % crate::tags::COLORS.len()].1;
    s.projects.push(Project { name: name.clone(), color, pinned: folder.into_iter().collect(), groups: Vec::new() });
    open(s, Some(&name));
}

/// Gives the project `name` the name `new`; an empty one changes nothing.
pub fn rename(s: &mut Settings, name: &str, new: &str) {
    let Some(i) = find(s, name).filter(|_| !new.trim().is_empty()) else { return };
    let new = free_name(s, new.trim(), Some(name));
    if s.project_open.as_deref() == Some(name) {
        s.project_open = Some(new.clone());
    }
    s.projects[i].name = new;
}

/// Forgets the project (no folder is touched on the disk).
pub fn remove(s: &mut Settings, name: &str) {
    if s.project_open.as_deref() == Some(name) {
        open(s, None);
    }
    s.projects.retain(|p| p.name != name);
}

pub fn recolor(s: &mut Settings, name: &str, color: u32) {
    if let Some(i) = find(s, name) {
        s.projects[i].color = color;
    }
}

fn free_name(s: &Settings, name: &str, except: Option<&str>) -> String {
    let taken = |n: &str| s.projects.iter().any(|p| Some(p.name.as_str()) != except && p.name.to_lowercase() == n.to_lowercase());
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|i| format!("{name} {i}")).find(|n| !taken(n)).unwrap_or_default()
}

/// The folders put away follow one renamed or deleted in rustyfiles, as the pinned ones do (`places::pins_follow`). Whether any did.
pub fn follow(s: &mut Settings, from: &Path, to: Option<&Path>) -> bool {
    let mut changed = false;
    for project in &mut s.projects {
        changed |= follow_in(&mut project.pinned, from, to);
        for group in &mut project.groups {
            changed |= follow_in(&mut group.folders, from, to);
        }
    }
    if let Some(pinned) = &mut s.projects_outside_pinned {
        changed |= follow_in(pinned, from, to);
    }
    for group in &mut s.projects_outside_groups {
        changed |= follow_in(&mut group.folders, from, to);
    }
    changed
}

fn follow_in(folders: &mut Vec<PathBuf>, from: &Path, to: Option<&Path>) -> bool {
    let Some(next) = crate::places::pins_after(folders, from, to) else { return false };
    *folders = next;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn each_project_has_its_own_folders() {
        let mut s = Settings { pinned: Some(paths(&["C:\\Everyday"])), ..Default::default() };
        add(&mut s, "Farm", Some("C:\\Farm".into()));
        assert_eq!((s.project_open.as_deref(), s.pinned.clone()), (Some("Farm"), Some(paths(&["C:\\Farm"]))));
        s.pinned = Some(paths(&["C:\\Farm", "C:\\Art"]));
        add(&mut s, "Film", None);
        assert_eq!(s.pinned, Some(Vec::new()));
        open(&mut s, Some("Farm"));
        assert_eq!(s.pinned, Some(paths(&["C:\\Farm", "C:\\Art"])));
        open(&mut s, Some("no such project"));
        assert_eq!(s.project_open.as_deref(), Some("Farm"));
        open(&mut s, None);
        assert_eq!((s.project_open.clone(), s.pinned.clone()), (None, Some(paths(&["C:\\Everyday"]))));
    }

    #[test]
    fn pins_nobody_changed_stay_the_usual_ones() {
        let mut s = Settings::default();
        assert_eq!(s.pinned, None);
        add(&mut s, "A", None);
        remove(&mut s, "A");
        assert_eq!((s.pinned, s.projects.len(), s.project_open), (None, 0, None));
    }

    #[test]
    fn names_stay_apart_and_the_open_project_is_renamed_with_its_folders() {
        let mut s = Settings::default();
        add(&mut s, "Art", None);
        add(&mut s, "art", Some("C:\\a".into()));
        assert_eq!(s.project_open.as_deref(), Some("art 2"));
        rename(&mut s, "art 2", " Models ");
        rename(&mut s, "Models", "  ");
        open(&mut s, None);
        open(&mut s, Some("Models"));
        assert_eq!(s.pinned, Some(paths(&["C:\\a"])));
    }

    #[test]
    fn folders_put_away_follow_a_rename() {
        let mut s = Settings { pinned: Some(paths(&["C:\\x\\y"])), ..Default::default() };
        add(&mut s, "A", Some("C:\\x".into()));
        add(&mut s, "B", None);
        assert!(follow(&mut s, Path::new("C:\\x"), Some(Path::new("C:\\z"))));
        assert_eq!(s.projects_outside_pinned, Some(paths(&["C:\\z\\y"])));
        assert_eq!(s.projects[0].pinned, paths(&["C:\\z"]));
        assert!(!follow(&mut s, Path::new("C:\\other"), None));
    }
}
