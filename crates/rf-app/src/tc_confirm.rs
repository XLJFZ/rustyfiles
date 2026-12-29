//! Total Commander's questions of F5, F6 and F8 (Settings → `tc_confirm_ops`, with `tc_keys`): a dialog that says what is about to be
//! copied, moved or deleted, lists the items, and for a copy or a move holds the target folder in a box that can be edited.
//! OK (Enter) does it, Cancel (Esc) does not.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rf_ui::input::{InputEvent, InputState};
use gpui::*;
use rf_ui::v_flex;
use rf_win::fileops::Transfer;

use crate::prompt::{Body, Button, Kind, text_box};
use crate::t;
use crate::theme::Palette;

/// The names the list shows, one per item, in the order given: the last part of each path (a drive's root shows whole).
pub(crate) fn item_names(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|p| rf_core::history::display_name(p)).collect()
}

/// The names the list shows for a shell folder's items (a phone's): the names the file list shows. Their paths are parsing names
/// whose last part is a shell id (`{B970C630-0000-0000-0000-000000000000}`), so [`item_names`] would list those.
pub(crate) fn shell_item_names(items: &[rf_win::shellfolder::ShellChild]) -> Vec<String> {
    items.iter().map(|c| c.name.clone()).collect()
}

/// What the target box holds, made into the folder to copy or move into: its edges trimmed and quotes taken off. `None` when it is
/// empty. Pure.
pub(crate) fn target_from_text(text: &str) -> Option<PathBuf> {
    let t = text.trim().trim_matches('"').trim();
    (!t.is_empty()).then(|| PathBuf::from(t))
}

/// Whether a target names a place that is not a folder on a disk, which is not made when it is missing (a phone's folder, an FTP
/// server): only Windows' engine reaches those.
fn is_shell_target(p: &Path) -> bool {
    rf_core::hyperdrive::is_cloud(p) || p.to_string_lossy().starts_with("::") || rf_win::ftp::is_remote(p)
}

/// The most names the list shows; the rest are counted in a last row ("and 12 more"), as the Status Center's cards count them.
const LIST_MOST: usize = 100;

/// The rows of the list: at most `most` names, and how many are left out. Pure.
pub(crate) fn listed(names: &[String], most: usize) -> (Vec<String>, usize) {
    let shown: Vec<String> = names.iter().take(most).cloned().collect();
    let left = names.len() - shown.len();
    (shown, left)
}

/// Whether a typed target says where it is by itself: a whole path of a disk or a share, or a shell place. Pure.
pub(crate) fn is_whole_target(p: &Path) -> bool {
    p.is_absolute() || is_shell_target(p)
}

/// The dialog's own controls: the target box (copy and move) and the list of items.
struct Confirm {
    target: Option<Entity<InputState>>,
    names: Vec<SharedString>,
    /// How many items the list leaves out (past [`LIST_MOST`]).
    left: usize,
    /// The keyboard's place when there is no box (a delete): inside the dialog, so its Enter and Esc reach it.
    focus: FocusHandle,
    _sub: Option<Subscription>,
}

impl Render for Confirm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let target = self.target.as_ref().map(|i| {
            let focused = i.read(cx).focus_handle(cx).is_focused(window);
            div().w_full().child(text_box(i, false, None, if focused { p.accent } else { p.border }, &p))
        });
        let mut list = v_flex()
            .id("tc-confirm-list")
            .w_full()
            .max_h(px(220.))
            .overflow_y_scroll()
            .rounded(crate::theme::RADIUS_SM)
            .border_1()
            .border_color(p.border)
            .bg(p.content_bg)
            .py_1();
        // (each row keeps its height and the list scrolls: a row that truncates its text may shrink in a flex column, so with more
        // names than the 220 px hold the rows were squeezed to a pixel each and the names showed as dashes, e.g. a Delete of 22 items)
        for name in &self.names {
            list = list.child(div().flex_shrink_0().px_2().py(px(2.)).text_sm().text_color(p.text).truncate().child(name.clone()));
        }
        if self.left > 0 {
            list = list.child(
                div().flex_shrink_0().px_2().py(px(2.)).text_sm().text_color(p.text_tertiary).child(t!("ve {n} öğe daha").replace("{n}", &self.left.to_string())),
            );
        }
        v_flex().w_full().gap_2().track_focus(&self.focus).children(target).child(list)
    }
}

fn body(names: Vec<String>, target_text: Option<String>, made: Rc<RefCell<Option<Entity<InputState>>>>) -> crate::prompt::MakeBody {
    Box::new(move |submit, window, cx| {
        let target = target_text.map(|text| {
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(t!("Hedef klasör"));
                s.set_value(text, window, cx);
                s.select_all(window, cx);
                s
            })
        });
        if let Some(t) = &target {
            let handle = t.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        *made.borrow_mut() = target.clone();
        let (names, left) = listed(&names, LIST_MOST);
        let names: Vec<SharedString> = names.into_iter().map(SharedString::from).collect();
        let view = cx.new(|cx| {
            let sub = target.as_ref().map(|i| {
                cx.subscribe_in(i, window, move |_: &mut Confirm, _, ev: &InputEvent, window, cx| {
                    // Enter in the box is OK
                    if let InputEvent::PressEnter { .. } = ev {
                        submit(window, cx);
                    }
                })
            });
            Confirm { target, names, left, focus: cx.focus_handle(), _sub: sub }
        });
        let (keys, enter) = (view.clone(), view.clone());
        Body {
            view: view.into(),
            has_keys: Rc::new(move |window: &Window, cx: &App| keys.read(cx).target.as_ref().is_some_and(|i| i.read(cx).focus_handle(cx).is_focused(window))),
            enter: Rc::new(move |_first: bool, window: &mut Window, cx: &mut App| {
                let confirm = enter.read(cx);
                let handle = match confirm.target.clone() {
                    Some(i) => i.read(cx).focus_handle(cx),
                    None => confirm.focus.clone(),
                };
                window.focus(&handle, cx);
            }),
        }
    })
}

/// F5 / F6: asks where `paths` go (`target` is what the box holds at first, the other pane's folder) and, when OK is pressed, calls
/// `run` with the folder. A folder of a disk that is not there yet is made first, on a worker. `names`: what the list shows for each
/// item, the names the file list shows (a phone's items have shell ids for the last part of their paths).
pub(crate) fn show_transfer(kind: Transfer, paths: Vec<PathBuf>, names: Vec<String>, target: String, window: &mut Window, cx: &mut App) {
    let n = crate::i18n::items(paths.len());
    let (title, message) = match kind {
        Transfer::Copy => (t!("Kopyala"), t!("{items} şuraya kopyalansın:").replace("{items}", &n)),
        Transfer::Move => (t!("Taşıma"), t!("{items} şuraya taşınsın:").replace("{items}", &n)),
    };
    let made: Rc<RefCell<Option<Entity<InputState>>>> = Rc::default();
    let form = body(names, Some(target), made.clone());
    let ok = Button::new(t!("Tamam"), Kind::Primary, move |_, _, cx| {
        let Some(input) = made.borrow().clone() else { return Ok(()) };
        let text = input.read(cx).value().to_string();
        let Some(dest) = target_from_text(&text) else { return Err(t!("Hedef klasörü yazın.").to_string()) };
        // (a bare name would be made in whatever folder the program was started from: the box wants a whole path)
        if !is_whole_target(&dest) {
            return Err(t!("Hedef klasörü yazın.").to_string());
        }
        start_transfer(kind, paths.clone(), dest, cx);
        Ok(())
    });
    crate::prompt::show_form(title, Some(message), form, vec![ok, Button::cancel()], window, cx);
}

/// Copies or moves `paths` into `dest`, making `dest` first when it is a disk folder that is missing.
fn start_transfer(kind: Transfer, paths: Vec<PathBuf>, dest: PathBuf, cx: &mut App) {
    if is_shell_target(&dest) {
        crate::status_center::transfer(cx, kind, paths, dest);
        return;
    }
    cx.spawn(async move |cx| {
        // (the disk is asked on a worker: a network folder can take its time)
        let (ready, dest) = cx
            .background_executor()
            .spawn(async move {
                let dest = rf_win::wide::typed_folder(&dest);
                let made = rf_win::wide::exact(&dest);
                let ready = made.is_dir() || !rf_win::fileops::device_named(&dest) && std::fs::create_dir_all(&made).is_ok();
                (ready, dest)
            })
            .await;
        cx.update(|cx| {
            if ready {
                crate::status_center::transfer(cx, kind, paths, dest);
            } else {
                log::warn!("tc confirm: the folder {} cannot be made", dest.display());
            }
        });
    })
    .detach();
}

/// F8 / Delete: lists `paths` and says where they go (the Recycle Bin, or gone for good); OK runs `run`.
pub(crate) fn show_delete(paths: &[PathBuf], permanent: bool, run: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) {
    show_delete_named(item_names(paths), permanent, run, window, cx)
}

/// [`show_delete`] for items that are told by their names (a phone's items: their paths are shell ids, not names).
pub(crate) fn show_delete_named(names: Vec<String>, permanent: bool, run: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) {
    let n = crate::i18n::items(names.len());
    let message = if permanent {
        t!("{items} geri alınamayacak şekilde silinsin mi?").replace("{items}", &n)
    } else {
        t!("{items} geri dönüşüm kutusuna taşınsın mı?").replace("{items}", &n)
    };
    let form = body(names, None, Rc::default());
    let ok = Button::new(t!("Sil"), if permanent { Kind::Danger } else { Kind::Primary }, move |_, _, cx| {
        run(cx);
        Ok(())
    });
    crate::prompt::show_form(t!("Sil"), Some(message), form, vec![ok, Button::cancel()], window, cx);
}

#[cfg(test)]
mod tests {
    use super::{is_whole_target, item_names, target_from_text};
    use std::path::PathBuf;

    #[test]
    fn the_target_box_is_a_folder_with_its_edges_and_quotes_taken_off() {
        assert_eq!(target_from_text(r#"  "D:\Backup\new"  "#), Some(PathBuf::from(r"D:\Backup\new")));
        assert_eq!(target_from_text(r"C:\x"), Some(PathBuf::from(r"C:\x")));
        assert_eq!(target_from_text("   "), None);
        assert_eq!(target_from_text(""), None);
    }

    #[test]
    fn a_bare_name_is_no_target() {
        use std::path::Path;
        assert!(is_whole_target(Path::new(r"D:\Backup\new")));
        assert!(is_whole_target(Path::new(r"\\server\share\x")));
        assert!(!is_whole_target(Path::new("new folder")));
        assert!(!is_whole_target(Path::new(r"sub\folder")));
    }

    /// A long list shows its first names and counts the rest.
    #[test]
    fn a_long_list_counts_what_it_leaves_out() {
        let names: Vec<String> = (0..22).map(|i| format!("IMG_{i:04}.jpg")).collect();
        assert_eq!(super::listed(&names, 100), (names.clone(), 0));
        let (shown, left) = super::listed(&names, 8);
        assert_eq!((shown.len(), left), (8, 14));
        assert_eq!(shown[0], "IMG_0000.jpg");
    }

    #[test]
    fn the_list_names_each_item_by_its_last_part() {
        let names = item_names(&[PathBuf::from(r"C:\a\report.txt"), PathBuf::from(r"C:\a\Photos")]);
        assert_eq!(names, vec!["report.txt".to_string(), "Photos".to_string()]);
    }

    /// A phone's item is listed by the name the file list shows, not by the last part of its parsing name.
    #[test]
    fn a_phone_item_is_listed_by_its_shown_name() {
        let parsing = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\?\usb#vid_04e8\SID-{10001,,1}\{EF5D3DB3}\{81246A98}\{B970C630-0000-0000-0000-000000000000}";
        let item = rf_win::shellfolder::ShellChild { name: "20250328_105620.jpg".into(), parsing: parsing.into(), is_folder: false, fs_path: None, size: Some(12345), modified_ms: None, created_ms: None };
        assert_eq!(super::shell_item_names(std::slice::from_ref(&item)), vec!["20250328_105620.jpg".to_string()]);
        assert_eq!(item_names(&[PathBuf::from(parsing)]), vec!["{B970C630-0000-0000-0000-000000000000}".to_string()], "what the path alone gives");
    }
}
