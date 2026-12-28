//! The list of the tabs in the order they were last used, over the folder while the keys of "Next / Previous tab in recently used
//! order" are held (issue 6087): that order cannot be seen in the tab bar. Here is when it comes and how it looks; the order and the
//! steps are the window's (`workspace::walk_tabs`).

use std::sync::Arc;

use gpui::*;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, tokens::icon, v_flex};

use crate::theme::{self, Palette};

/// How long the keys are held before the list comes. WHY not at once: a quick press only goes back to the tab used before, and a list
/// that came for that moment would be a flash in the middle of the window (Firefox waits as long).
pub const WAIT_MS: u64 = 200;

/// Rows shown at most; past them the list scrolls with the tab reached.
const VISIBLE: usize = 12;
const ROW_H: f32 = 34.;
const ROW_GAP: f32 = 2.;
const WIDTH: f32 = 460.;
// (pixels and not `p_2` and its like: those grow with the text size, and the place is cut to the room that is left, see `text_room`)
const PANEL_PAD: f32 = 8.;
const ROW_PAD: f32 = 12.;
const GAP: f32 = 12.;
/// The most of the room beside the icon that a name takes when the tab also has a place to show.
const NAME_SHARE: f32 = 0.6;

/// When the list comes after a step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Comes {
    Never,
    /// After [`WAIT_MS`], if the keys are still held then.
    Soon,
    Now,
}

/// After a step in a window of `tabs` tabs. `held`: a Ctrl, Alt, Shift or Windows key of the shortcut is down. `again`: it was down
/// since the step before, so this is not a quick press.
pub fn comes(tabs: usize, held: bool, again: bool) -> Comes {
    // (with two tabs there is only the other one to go to, and with no key to hold nothing would take the list away again)
    if !held || tabs <= 2 {
        Comes::Never
    } else if again {
        Comes::Now
    } else {
        Comes::Soon
    }
}

/// The list of one walk through the tabs, from its first step until the keys are let go.
pub struct RecentTabList {
    /// It has come (before: it waits, see [`Comes::Soon`]).
    pub up: bool,
    pub scroll: ScrollHandle,
    /// The row it was scrolled to: again only when another one is reached, so the wheel can take the list elsewhere meanwhile.
    pub scrolled_to: Option<usize>,
    /// The wait; dropped with the list, so a wait that is over too late shows nothing.
    pub _wait: Option<Task<()>>,
}

pub struct Row {
    pub icon: L,
    /// The picture the tab shows for its folder, instead of `icon`.
    pub picture: Option<Arc<RenderImage>>,
    /// Home with Windows' pictures on the tabs.
    pub windows_home: bool,
    pub name: SharedString,
    /// The folder that holds the tab's folder, already cut to the room it has; empty for a page such as Home.
    pub place: SharedString,
    /// The left button pressed on the row. WHY not a click: the keys are often let go before the button is, the list goes with them, and
    /// there would be no row left for the click.
    pub pick: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>,
}

/// The panel's width in a window `viewport_w` wide.
pub fn width(viewport_w: f32) -> f32 {
    WIDTH.min(viewport_w - 32.).max(0.)
}

/// The room for a row's name and place together: the panel less its border and padding, the row's padding, the icon and the two gaps.
fn text_room(panel_w: f32) -> f32 {
    (panel_w - 2. * (1. + PANEL_PAD + ROW_PAD) - f32::from(icon::SM) - 2. * GAP).max(0.)
}

/// The room for a tab's place in a panel `panel_w` wide, beside a name that would take `name_w`.
pub fn place_room(panel_w: f32, name_w: f32) -> f32 {
    let room = text_room(panel_w);
    room - name_w.min(room * NAME_SHARE)
}

/// Whether `at` is on the panel whose rows `scroll` scrolls.
pub fn over(scroll: &ScrollHandle, at: Point<Pixels>) -> bool {
    scroll.bounds().dilate(px(PANEL_PAD + 1.)).contains(&at)
}

/// Hears the wheel for the list; the window draws it before the folder. WHY: while the list is up a key is held, mostly Ctrl, and a
/// folder takes Ctrl and the wheel for the size of its items wherever the pointer is in it, before anything drawn after it hears of it.
pub fn wheel(scroll: &ScrollHandle) -> AnyElement {
    let scroll = scroll.clone();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let view = window.current_view();
            window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !over(&scroll, ev.position) {
                    return;
                }
                let d = ev.delta.pixel_delta(window.line_height());
                // (with Shift held the wheel arrives as a sideways scroll)
                let by = if d.y != px(0.) { d.y } else { d.x };
                let y = (scroll.offset().y + by).clamp(-scroll.max_offset().y, px(0.));
                scroll.set_offset(point(px(0.), y));
                cx.stop_propagation();
                cx.notify(view);
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

/// The list in the middle of a window `viewport` large; `reached`: the row of the tab that opens when the keys are let go.
pub fn panel(rows: Vec<Row>, reached: usize, scroll: &ScrollHandle, viewport: Size<Pixels>, p: &Palette) -> AnyElement {
    let w = width(f32::from(viewport.width));
    let name_max = text_room(w) * NAME_SHARE;
    let most_h = (VISIBLE as f32 * (ROW_H + ROW_GAP) - ROW_GAP).min(f32::from(viewport.height) - 64.).max(ROW_H);
    let mut list = v_flex().id("recent-tabs").gap(px(ROW_GAP)).max_h(px(most_h)).overflow_y_scroll().track_scroll(scroll);
    for (i, row) in rows.into_iter().enumerate() {
        let sel = i == reached;
        let has_place = !row.place.is_empty();
        list = list.child(
            h_flex()
                .id(("recent-tab", i))
                .h(px(ROW_H))
                .flex_shrink_0()
                .px(px(ROW_PAD))
                .gap(px(GAP))
                .items_center()
                .rounded(theme::RADIUS_SM)
                .text_sm()
                .cursor_pointer()
                .when(sel, |d| d.bg(p.selection))
                .when(!sel, |d| d.hover(|s| s.bg(p.hover)))
                .on_mouse_down(MouseButton::Left, row.pick)
                .child(match row.picture {
                    Some(image) => img(image).size(icon::SM).flex_shrink_0().into_any_element(),
                    None if row.windows_home => crate::icons::windows_home_icon(icon::SM),
                    None => Icon::new(row.icon).size(icon::SM).text_color(if sel { p.accent } else { p.text_secondary }).into_any_element(),
                })
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .map(|d| if has_place { d.flex_shrink_0().max_w(px(name_max)) } else { d.flex_1() })
                        .child(row.name),
                )
                .when(has_place, |d| {
                    d.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_right()
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .child(row.place),
                    )
                }),
        );
    }
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            // (the pointer over the list is not over the folder behind it)
            v_flex().w(px(w)).p(px(PANEL_PAD)).rounded(theme::RADIUS).bg(p.card_bg).border_1().border_color(p.border).shadow_lg().occlude().child(list),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Comes, comes, place_room, width};

    #[test]
    fn the_list_waits_at_the_first_press_and_is_there_at_the_second() {
        assert_eq!(comes(5, true, false), Comes::Soon);
        assert_eq!(comes(5, true, true), Comes::Now);
        assert_eq!(comes(3, true, true), Comes::Now);
    }

    #[test]
    fn there_is_no_list_with_two_tabs_or_with_no_key_held() {
        for again in [false, true] {
            assert_eq!(comes(2, true, again), Comes::Never);
            assert_eq!(comes(1, true, again), Comes::Never);
            assert_eq!(comes(9, false, again), Comes::Never, "nothing would take it away again");
        }
    }

    #[test]
    fn a_place_has_the_room_a_short_name_leaves_and_never_less_than_its_share() {
        let room = 460. - 2. * (1. + 8. + 12.) - 14. - 2. * 12.;
        assert_eq!(place_room(460., 50.), room - 50.);
        assert!((place_room(460., 5000.) - room * 0.4).abs() < 0.01, "a long name does not push the place out");
        assert_eq!(place_room(20., 50.), 0., "a window too small for anything asks for no less than nothing");
        assert_eq!((width(1200.), width(300.), width(10.)), (460., 268., 0.));
    }
}
