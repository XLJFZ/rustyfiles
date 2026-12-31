//! Notices: something rustyfiles turned on by itself, said once in a strip at the window's foot, with a button that turns it off again.
//!
//! WHY A STRIP AND NOT A WINDOWS NOTIFICATION. The first notices were Windows notifications (toasts). With rustyfiles as the shell
//! there is no Explorer, and Windows did not put the notification on screen: Windows took it, the notice was marked as shown, and
//! nobody saw it (tried here, and a user asked in Discord what the "speckles" in the address bar were). A strip in the window is seen
//! by whoever opens a window, in shell mode or beside Explorer, with "Do not disturb" on or not.
//!
//! One notice at a time, before any tip (`suggest`), and never hidden by "Önerileri gösterme": a notice tells what changed, it does
//! not suggest anything. Each one is answered once (either button) and does not come back.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rf_ui::{Icon, IconName as L, tokens::icon};
use gpui::*;
use rf_ui::{FluentBuilder as _, h_flex};

use crate::folder_view::{FolderView, NotWatched};
use crate::settings::{self, Settings};
use crate::settings_nav::{Place, Sub};
use crate::t;
use crate::theme::{self, Palette};

/// A notice that waits to be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The season's decorations are on (`seasonal`).
    Seasonal,
    /// An update turned running in the background on (`Settings::migrate`).
    Background,
    /// Live wallpaper support was turned on by itself because Wallpaper Engine or Lively runs (`shell::cover`).
    LiveWallpaper,
    /// The administrator helper set up for this user is older than this build and must be set up again (`admin_helper::OUTDATED`).
    /// Asked at every start until it is done or the switch is turned off: an old helper answers any program of the user.
    HelperUpdate,
}

/// Whether the strip offers the season's decorations. Off since 2026-12-14: the decorations are off for everyone and only whoever
/// looks for them in Settings turns them on.
const OFFER_SEASONAL: bool = false;

/// The stamp of the season whose notice was answered (`Settings::seasonal_strip_seen`).
fn season_stamp() -> Option<String> {
    crate::seasonal::season_now().map(|s| format!("{}-{:02}-{:02}", s.first.0, s.first.1, s.first.2))
}

/// The notice that waits, if any. `helper_outdated`: `admin_helper::OUTDATED`.
pub fn due(s: &Settings, helper_outdated: bool) -> Option<Notice> {
    if helper_outdated {
        return Some(Notice::HelperUpdate);
    }
    if s.live_wallpaper_notice_due {
        return Some(Notice::LiveWallpaper);
    }
    if s.background_notice_due {
        return Some(Notice::Background);
    }
    // (the decorations are off by default: the strip offers them once a season)
    if OFFER_SEASONAL && !s.seasonal_decor && season_stamp().is_some_and(|stamp| s.seasonal_strip_seen != stamp) {
        return Some(Notice::Seasonal);
    }
    None
}

impl Notice {
    /// Its icon, its text, and the label of its own button: the one that turns the thing off (for the seasonal offer: on).
    fn texts(self) -> (L, &'static str, &'static str) {
        match self {
            Notice::HelperUpdate => (
                L::ShieldCheck,
                t!("Yönetici yardımcısı için bir güvenlik güncellemesi var. Güncellemek için Windows bir kez izin soracak."),
                t!("Yardımcıyı kapat"),
            ),
            Notice::Seasonal => (L::Sparkles, t!("Yılbaşı süsleri hazır: Dock'ta kar, arama kutularında buz. Açmak ister misin?"), t!("Süsleri aç")),
            Notice::Background => (
                L::Zap,
                t!("rustyfiles artık pencere kapanınca arka planda hazır bekliyor, böylece klasörler birkaç kat hızlı açılıyor. Bildirim alanında simgesi durur."),
                t!("Arka planı kapat"),
            ),
            Notice::LiveWallpaper => (
                L::Layers,
                t!("Hareketli bir duvar kâğıdı programı çalıştığı için “Hareketli duvar kâğıtlarıyla çalış” açıldı: duvar kâğıdı simgelerin arkasında görünür."),
                t!("Desteği kapat"),
            ),
        }
    }

    /// Where its switch is in Settings.
    fn place(self) -> Place {
        Place::sub(match self {
            Notice::Seasonal => Sub::GeneralSeasonal,
            Notice::Background => Sub::WindowsStartup,
            Notice::LiveWallpaper => Sub::Desktop,
            Notice::HelperUpdate => Sub::Admin,
        })
    }

    /// Answered: it does not come back. `off`: its own button was pressed (the thing it tells about is turned off; the seasonal
    /// decorations, which it offers, are turned on).
    fn answer(self, off: bool, s: &mut Settings) {
        match self {
            Notice::Seasonal => {
                if let Some(stamp) = season_stamp() {
                    s.seasonal_strip_seen = stamp;
                }
                if off {
                    s.seasonal_decor = true;
                }
            }
            Notice::Background => {
                s.background_notice_due = false;
                if off {
                    s.run_in_background = false;
                    // (the tip that offers it would ask again otherwise)
                    if !s.tips_done.iter().any(|t| t == "background") {
                        s.tips_done.push("background".into());
                    }
                }
            }
            Notice::LiveWallpaper => {
                s.live_wallpaper_notice_due = false;
                if off {
                    s.desktop_live_wallpaper = false;
                }
            }
            // (not a setting: the helper's state is the task's; see `act`)
            Notice::HelperUpdate => {}
        }
    }
}

/// What a button of the helper's notice does: "Güncelle" sets the helper up again, its off button removes it (both through Windows'
/// prompt); it is not asked again in this run either way (a declined prompt asks at the next start).
fn act_on_helper(update: bool, cx: &mut App) {
    crate::admin_helper::OUTDATED.store(false, std::sync::atomic::Ordering::Relaxed);
    if !crate::admin_helper::busy() {
        crate::admin_helper::toggle(update, cx);
    }
}

/// The notice's strip at the window's foot, when one waits.
pub fn strip(p: &Palette, cx: &mut App) -> Option<AnyElement> {
    let p = *p;
    let notice = due(cx.global::<Settings>(), crate::admin_helper::OUTDATED.load(std::sync::atomic::Ordering::Relaxed))?;
    let (icon, text, off_label) = notice.texts();
    if notice == Notice::HelperUpdate {
        return Some(
            h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .border_t_1()
                .border_color(p.divider)
                .text_xs()
                .text_color(p.text_secondary)
                .child(Icon::new(icon).size(icon::XS).text_color(p.accent))
                .child(div().flex_1().min_w_0().child(text))
                .child(notice_button("helper-update", t!("Güncelle"), true, p).on_click(|_, _, cx| act_on_helper(true, cx)))
                .child(notice_button("helper-off", off_label, false, p).on_click(|_, _, cx| act_on_helper(false, cx)))
                .into_any_element(),
        );
    }
    let button = move |id: &'static str, label: &'static str, accent: bool| notice_button(id, label, accent, p);
    Some(
        h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text_secondary)
            .child(Icon::new(icon).size(icon::XS).text_color(p.accent))
            .child(div().flex_1().min_w_0().child(text))
            // (the seasonal strip offers something: its own button comes first and stands out)
            .when(notice == Notice::Seasonal, |d| d.child(button("notice-offer", off_label, true).on_click(move |_, _, cx| settings::update(cx, |s| notice.answer(true, s)))))
            .child(button("notice-ok", t!("Tamam"), notice != Notice::Seasonal).on_click(move |_, _, cx| settings::update(cx, |s| notice.answer(false, s))))
            .child(button("notice-settings", t!("Ayarlar"), false).on_click(move |_, _, cx| {
                settings::update(cx, |s| notice.answer(false, s));
                // (deferred: this click runs inside the window's update, which Settings' own window update cannot nest in)
                cx.defer(move |cx| {
                    crate::settings_view::open_place(notice.place(), cx);
                    crate::workspace::show_settings(cx);
                });
            }))
            .when(notice != Notice::Seasonal, |d| d.child(button("notice-off", off_label, false).on_click(move |_, _, cx| settings::update(cx, |s| notice.answer(true, s)))))
            .into_any_element(),
    )
}

/// The folders whose [`folder_strip`] was answered, until they are watched again or the program ends; true: also the one that says it is
/// not tried any more, which is news after the first.
static ANSWERED: Mutex<BTreeMap<PathBuf, bool>> = Mutex::new(BTreeMap::new());

/// What the strip says about a folder that could not be watched.
fn not_watched_text(n: &NotWatched) -> String {
    let name = rf_core::history::display_name(&n.folder);
    let mut text = match n.limit {
        Some(setting) => t!("“{name}” kendiliğinden yenilenmiyor: sistemin klasör izleme sınırına ({setting}) ulaşıldı.").replace("{setting}", setting),
        None => t!("“{name}” kendiliğinden yenilenmiyor: sistem bu klasörü izleyemedi ({error}).").replace("{error}", &n.error),
    }
    // (last: a folder may be named like a placeholder)
    .replace("{name}", &name);
    if n.gave_up {
        text.push(' ');
        text.push_str(t!("Artık kendiliğinden yeniden denenmiyor: yalnızca Yenile yeniden dener."));
    }
    text
}

fn answered() -> MutexGuard<'static, BTreeMap<PathBuf, bool>> {
    ANSWERED.lock().unwrap_or_else(|e| e.into_inner())
}

/// `folder` is watched (again): should that end once more, it is news.
pub fn folder_watched(folder: &Path) {
    answered().remove(folder);
}

/// OK was pressed on the strip about `n`.
pub fn answer(n: &NotWatched) {
    *answered().entry(n.folder.clone()).or_default() |= n.gave_up;
}

#[cfg(test)]
pub fn has_news(n: &NotWatched) -> bool {
    unanswered(std::iter::once(n)).is_some()
}

/// The first of `panes`' folders the strip has something to say about.
fn unanswered<'a>(mut panes: impl Iterator<Item = &'a NotWatched>) -> Option<&'a NotWatched> {
    let answered = answered();
    panes.find(|n| answered.get(&n.folder).is_none_or(|ended| n.gave_up && !ended))
}

/// The strip about a folder on the screen that could not be watched (issue 6346): what other programs change in it shows only after a
/// refresh, and nothing said so. `panes`: the active one first. The view tries to watch it again by itself, Refresh does so at once, and
/// the strip goes when that works. Answered with OK, it comes back for that folder only to say that the tries have ended.
pub fn folder_strip<'a>(p: &Palette, panes: impl Iterator<Item = &'a Entity<FolderView>>, cx: &App) -> Option<AnyElement> {
    let p = *p;
    let mut panes: Vec<_> = panes.filter_map(|v| v.read(cx).not_watched().map(|n| (v, n))).collect();
    let n = unanswered(panes.iter().map(|(_, n)| *n))?;
    let n = n.clone();
    let text = not_watched_text(&n);
    // (one strip for both panes on the same folder: Refresh is for both)
    panes.retain(|(_, other)| other.folder == n.folder);
    let refreshed: Vec<_> = panes.iter().map(|(v, _)| v.downgrade()).collect();
    Some(
        h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text_secondary)
            .child(Icon::new(L::Info).size(icon::XS).text_color(p.accent))
            .child(div().flex_1().min_w_0().child(text))
            .child(notice_button("not-watched-refresh", t!("Yenile"), true, p).on_click(move |_, _, cx| {
                for v in &refreshed {
                    let _ = v.update(cx, |v, cx| v.refresh(cx));
                }
            }))
            .child(notice_button("not-watched-ok", t!("Tamam"), false, p).on_click(move |_, _, cx| {
                answer(&n);
                // (another window may show the same folder)
                cx.refresh_windows();
            }))
            .into_any_element(),
    )
}

/// A text button of a notice strip.
fn notice_button(id: &'static str, label: &'static str, accent: bool, p: Palette) -> Stateful<Div> {
    rf_ui::a11y::button(div().id(id), label)
        .px_2()
        .py_0p5()
        .flex_shrink_0()
        .rounded(theme::RADIUS_SM)
        .cursor_pointer()
        .when(accent, |d| d.text_color(p.accent))
        .hover(|st| st.bg(p.hover))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::{Notice, due};
    use crate::settings::Settings;

    /// Issue 6346: the setting is named when its limit is the reason, else the system's own words are shown.
    #[test]
    fn the_strip_says_why_a_folder_does_not_refresh() {
        let mut n = super::NotWatched { folder: "/home/a/Notes {error}".into(), limit: Some("fs.inotify.max_user_instances"), error: "E".into(), gave_up: false };
        let text = super::not_watched_text(&n);
        assert!(text.contains("Notes {error}") && text.contains("fs.inotify.max_user_instances"), "{text}");
        n.limit = None;
        let text = super::not_watched_text(&n);
        assert!(text.contains("Notes {error}") && text.contains("(E)"), "{text}");
        n.gave_up = true;
        let ended = super::not_watched_text(&n);
        assert!(ended.starts_with(&text) && ended.len() > text.len(), "{ended}");
    }

    #[test]
    fn an_answered_folder_strip_is_news_again_once_the_folder_was_watched() {
        let of = |folder: &str| super::NotWatched { folder: folder.into(), limit: None, error: "E".into(), gave_up: false };
        let (a, b) = (of("/answered-test/a"), of("/answered-test/b"));
        let shown = || super::unanswered([&a, &b].into_iter()).cloned();
        assert_eq!(shown(), Some(a.clone()), "the active pane's first");
        super::answer(&a);
        assert_eq!(shown(), Some(b.clone()), "an answer is for its own folder");
        super::answer(&b);
        assert_eq!(shown(), None);
        let ended = super::NotWatched { gave_up: true, ..a.clone() };
        assert_eq!(super::unanswered(std::iter::once(&ended)), Some(&ended), "that the tries ended is news");
        super::answer(&ended);
        assert_eq!(super::unanswered(std::iter::once(&ended)), None);
        assert_eq!(shown(), None, "trying anew after that is not");
        super::folder_watched(&a.folder);
        assert_eq!(shown(), Some(a.clone()));
        super::folder_watched(&b.folder);
    }

    #[test]
    fn a_notice_waits_until_it_is_answered_and_the_live_wallpaper_one_comes_first() {
        let mut s = Settings::default();
        // (the seasonal offer answered, whatever today is)
        s.seasonal_strip_seen = super::season_stamp().unwrap_or_default();
        assert_eq!(due(&s, false), None);
        s.background_notice_due = true;
        s.live_wallpaper_notice_due = true;
        assert_eq!(due(&s, false), Some(Notice::LiveWallpaper));
        Notice::LiveWallpaper.answer(true, &mut s);
        assert!(!s.desktop_live_wallpaper, "its off button turns the support off");
        assert_eq!(due(&s, false), Some(Notice::Background));
        Notice::Background.answer(false, &mut s);
        assert_eq!(due(&s, false), None);
        assert!(s.run_in_background, "Tamam keeps what was turned on");
    }

    #[test]
    fn turning_the_background_off_from_its_notice_settles_the_tip_too() {
        let mut s = Settings::default();
        s.background_notice_due = true;
        Notice::Background.answer(true, &mut s);
        assert!(!s.run_in_background);
        assert!(s.tips_done.iter().any(|t| t == "background"));
    }

    /// The decorations are off by default; while the strip offers them, it does so once a season, and its own button turns them on.
    #[test]
    fn the_seasonal_strip_offers_the_decorations_once() {
        let mut s = Settings::default();
        assert!(!s.seasonal_decor);
        if !super::OFFER_SEASONAL || super::season_stamp().is_none() {
            assert_eq!(due(&s, false), None, "no offer");
            return;
        }
        assert_eq!(due(&s, false), Some(Notice::Seasonal));
        Notice::Seasonal.answer(true, &mut s);
        assert!(s.seasonal_decor);
        assert_eq!(due(&s, false), None);
        let mut s = Settings::default();
        Notice::Seasonal.answer(false, &mut s);
        assert!(!s.seasonal_decor, "Tamam leaves them off");
        assert_eq!(due(&s, false), None);
    }

    #[test]
    fn an_outdated_helper_comes_before_every_other_notice() {
        let mut s = Settings::default();
        s.live_wallpaper_notice_due = true;
        assert_eq!(due(&s, true), Some(Notice::HelperUpdate));
        assert_eq!(due(&s, false), Some(Notice::LiveWallpaper));
    }
}
