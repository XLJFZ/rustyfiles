//! What the Status column says about an item of a cloud sync folder: Windows' own state (`System.StorageProviderState`, read by
//! `rf_win::syncstatus`) and the marks the sync program adds to it (OneDrive's "Shared" and "Shortcut").
//!
//! The entry's attributes alone (`sortkeys::sync_rank`) cannot tell a file that is still being uploaded from one that is up to date:
//! an edited OneDrive file keeps the very same attributes from the save until the upload is done (issue 2198).

use std::path::PathBuf;

use crate::entry::Entry;
use crate::sortkeys::{SYNC_ALWAYS_HERE, SYNC_AVAILABLE, SYNC_ONLINE_ONLY, sync_rank};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncState {
    OnlineOnly,
    Available,
    AlwaysHere,
    Pending,
    Syncing,
    Error,
    Warning,
    /// Left out of the sync by the program or by the user.
    Excluded,
}

impl SyncState {
    /// `System.StorageProviderState` as Windows' property schema lists it (4, 5 and 10 are all "Sync pending" there).
    pub fn from_windows(value: u32) -> Option<Self> {
        Some(match value {
            1 => Self::OnlineOnly,
            2 => Self::Available,
            3 => Self::AlwaysHere,
            4 | 5 | 10 => Self::Pending,
            6 => Self::Syncing,
            7 => Self::Error,
            8 => Self::Warning,
            9 => Self::Excluded,
            _ => return None,
        })
    }

    /// The state the attributes alone give: shown until Windows has answered, and for a provider that reports none.
    pub fn of_entry(e: &Entry) -> Option<Self> {
        match sync_rank(e) {
            SYNC_ONLINE_ONLY => Some(Self::OnlineOnly),
            SYNC_AVAILABLE => Some(Self::Available),
            SYNC_ALWAYS_HERE => Some(Self::AlwaysHere),
            _ => None,
        }
    }

    /// The state ends by itself, without a change on the disk that a folder watcher could see: it has to be asked again.
    pub fn passing(self) -> bool {
        matches!(self, Self::Pending | Self::Syncing | Self::Error | Self::Warning)
    }
}

/// A mark of the sync program's own: its text in the program's language, and its icon.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SyncMark {
    pub label: String,
    /// The file the icon is in and its index there (negative: a resource id).
    pub icon: Option<(PathBuf, i32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncStatus {
    pub state: Option<SyncState>,
    pub marks: Vec<SyncMark>,
}

/// An icon reference as Windows writes it, `file,index`; without an index it is the file's first icon.
pub fn icon_reference(text: &str) -> Option<(PathBuf, i32)> {
    let text = text.trim();
    let (file, index) = match text.rsplit_once(',') {
        Some((file, index)) => match index.trim().parse::<i32>() {
            Ok(index) => (file, index),
            Err(_) => (text, 0),
        },
        None => (text, 0),
    };
    let file = file.trim().trim_matches('"');
    (!file.is_empty()).then(|| (PathBuf::from(file), index))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{EntryKind, attrs};
    use crate::sortkeys::ATTR_PINNED;

    #[test]
    fn windows_states_map_to_the_columns_states() {
        let got: Vec<_> = (0..12).map(SyncState::from_windows).collect();
        use SyncState::*;
        assert_eq!(
            got,
            [
                None,
                Some(OnlineOnly),
                Some(Available),
                Some(AlwaysHere),
                Some(Pending),
                Some(Pending),
                Some(Syncing),
                Some(Error),
                Some(Warning),
                Some(Excluded),
                Some(Pending),
                None
            ]
        );
    }

    #[test]
    fn only_states_that_end_by_themselves_are_asked_again() {
        use SyncState::*;
        assert!([Pending, Syncing, Error, Warning].iter().all(|s| s.passing()));
        assert!([OnlineOnly, Available, AlwaysHere, Excluded].iter().all(|s| !s.passing()));
    }

    #[test]
    fn attributes_stand_in_until_windows_answers() {
        let file = |a: u32, cloud: bool| {
            let mut e = Entry::new("a", EntryKind::File, 1, 1, 1, a);
            e.cloud = cloud;
            e
        };
        assert_eq!(SyncState::of_entry(&file(attrs::OFFLINE, true)), Some(SyncState::OnlineOnly));
        assert_eq!(SyncState::of_entry(&file(attrs::ARCHIVE, true)), Some(SyncState::Available));
        assert_eq!(SyncState::of_entry(&file(ATTR_PINNED, true)), Some(SyncState::AlwaysHere));
        assert_eq!(SyncState::of_entry(&file(attrs::ARCHIVE, false)), None);
    }

    #[test]
    fn an_icon_reference_splits_at_its_last_comma() {
        let at = |s: &str| icon_reference(s).map(|(p, i)| (p.to_string_lossy().into_owned(), i));
        assert_eq!(at(r"C:\OneDrive\FileSync.Resources.dll,-582"), Some((r"C:\OneDrive\FileSync.Resources.dll".into(), -582)));
        assert_eq!(at(r"C:\a, b\x.dll, 3"), Some((r"C:\a, b\x.dll".into(), 3)));
        assert_eq!(at(r"C:\a, b\x.ico"), Some((r"C:\a, b\x.ico".into(), 0)));
        assert_eq!(at(r#""C:\a\x.ico""#), Some((r"C:\a\x.ico".into(), 0)));
        assert_eq!(at(" "), None);
        assert_eq!(at(",-5"), None);
    }
}
