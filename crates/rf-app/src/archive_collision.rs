//! Questions for archive extraction before it writes (issue 5103): names that the destination's
//! case rules fold together, and symbolic links that extraction has to skip.

use std::sync::mpsc::Sender;

use gpui::{App, Window};
use rf_archive::{CaseConflict, CollisionChoice};

use crate::t;

/// A background extraction asks the window about its archive and waits for the answer.
pub struct Ask {
    pub conflicts: Vec<CaseConflict>,
    pub reply: Sender<Option<CollisionChoice>>,
}

/// Shows the collision question for one archive. Escape (or closing the prompt) drops the reply,
/// which extraction reads as cancelled.
pub fn prompt(
    conflicts: &[CaseConflict],
    window: &mut Window,
    cx: &mut App,
) -> futures::channel::oneshot::Receiver<usize> {
    const SHOWN: usize = 5;
    let mut lines: Vec<String> = conflicts
        .iter()
        .take(SHOWN)
        .map(|c| c.entries.iter().map(|e| e.path.as_str()).collect::<Vec<_>>().join("  ↔  "))
        .collect();
    if conflicts.len() > SHOWN {
        lines.push(format!("… +{}", conflicts.len() - SHOWN));
    }
    let list = lines.join("\n");
    let body = t!(
        "{list}\n\nİkisini de tut: ikisi de çıkarılır, biri adına \" (2)\" eklenir.\nİlkini tut: yalnız ilk girdi çıkarılır.\nSonunkini tut: yalnız son girdi çıkarılır.\nİptal için Esc."
    )
    .replace("{list}", &list);
    let labels = vec![
        (t!("İkisini de tut").into(), crate::prompt::Kind::Primary),
        (t!("İlkini tut").into(), crate::prompt::Kind::Normal),
        (t!("Sonunkini tut").into(), crate::prompt::Kind::Normal),
    ];
    crate::prompt::pick_rich(t!("Arşivde ad çakışması"), body, None, labels, window, cx)
}

/// The button pressed in [`prompt`]: 0 keep both, 1 first, 2 last. Anything else cancels.
pub fn choice(index: usize) -> Option<CollisionChoice> {
    match index {
        0 => Some(CollisionChoice::KeepBoth),
        1 => Some(CollisionChoice::KeepFirst),
        2 => Some(CollisionChoice::KeepLast),
        _ => None,
    }
}

/// Extraction cannot show the question when no main (folder) window is open. Answer as
/// extraction did before issue 5103: keep both and let extraction proceed (never a silent cancel).
pub(crate) fn choice_when_no_window() -> Option<CollisionChoice> {
    Some(CollisionChoice::KeepBoth)
}

/// Whether the collision answer left archive members out. Like a skipped existing-file clash,
/// this must keep the archive out of the Recycle Bin: the left-out entries exist only in it.
pub(crate) fn choice_leaves_entries_out(answer: Option<CollisionChoice>) -> bool {
    answer != Some(CollisionChoice::KeepBoth)
}

/// Says after a successful extraction how many links could not be written.
pub fn notify_skipped_links(n: u64, cx: &mut App) {
    if n == 0 {
        return;
    }
    let mains = crate::workspace::main_windows(cx);
    let Some(w) = cx.active_window().filter(|w| mains.iter().any(|m| m.window_id() == w.window_id())).or_else(|| mains.first().copied()) else {
        return;
    };
    let title = t!("Arşivdeki bağlantılar");
    let body = t!("Windows bu arşivdeki sembolik bağlantıları yeniden oluşturamıyor; atlanan bağlantı: {n}.").replace("{n}", &n.to_string());
    let _ = w.update(cx, move |_, window, cx| crate::prompt::notice(title, body, window, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_map_to_the_extraction_choices_and_escape_cancels() {
        assert_eq!(choice(0), Some(CollisionChoice::KeepBoth));
        assert_eq!(choice(1), Some(CollisionChoice::KeepFirst));
        assert_eq!(choice(2), Some(CollisionChoice::KeepLast));
        assert_eq!(choice(3), None);
    }

    #[test]
    fn no_window_keeps_both_instead_of_cancelling_the_extraction() {
        assert_eq!(choice_when_no_window(), Some(CollisionChoice::KeepBoth));
    }

    #[test]
    fn only_keep_both_leaves_nothing_out_for_the_recycle_decision() {
        assert!(!choice_leaves_entries_out(Some(CollisionChoice::KeepBoth)));
        assert!(choice_leaves_entries_out(Some(CollisionChoice::KeepFirst)));
        assert!(choice_leaves_entries_out(Some(CollisionChoice::KeepLast)));
        assert!(choice_leaves_entries_out(None), "a cancelled answer wrote nothing");
    }
}
