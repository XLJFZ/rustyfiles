//! A tab dragged onto the edge of the folder splits the view (discussion 3230): the tab's folder and the one of the tab used before it
//! stand side by side in one tab. Let go of in the middle, the tab goes into a window of its own, as before.
//! Over another window's edge it splits that window's view, and in the middle it becomes one of its tabs, as before.
//! Where the view is split already, it takes the place of the pane at that edge, and that pane becomes a tab of its own.
//! The tab of Settings can be dragged beside a folder in the same way (issue 281); nothing else puts them into a pane.
//! While the tab is held, the half it would take is shown. In the middle it says what letting go does,
//! and in another window a place for the tab opens among the tabs there. All of it fades in and out (Settings > Animations).

use std::time::{Duration, Instant};

use gpui::*;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, motion, tokens::icon};

use super::{FolderView, Location, Tab, TabDrag, TabDragPopupHost, Workspace, beside_slot, recent_order};
use crate::t;
use crate::theme::{self, Palette};

/// The share of the folder's width (or height, with the panes one above the other) that each edge takes. WHY not half: the middle
/// has to stay wide enough to hit for the drop that was there before, the new window.
const EDGE: f32 = 0.3;

/// Where a dragged tab would go in the split.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct TabSplit {
    /// The tab it joins (an index into the window's tabs).
    partner: usize,
    /// It becomes the first pane (the left or the upper one), not the second.
    first: bool,
}

/// How long what a dragged tab brings up takes to come and to go.
const SHOW: Duration = rf_ui::tokens::motion::STANDARD;

/// Something a dragged tab brings up. It fades in and out, and while it goes away it is still what it was last. Turning back on the way
/// goes on from where it is.
pub(super) struct Shown<T> {
    what: Option<T>,
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl<T> Default for Shown<T> {
    fn default() -> Self {
        Self { what: None, from: 0., to: 0., since: None }
    }
}

impl<T: Clone> Shown<T> {
    /// Up already, in full.
    fn standing(what: T) -> Self {
        Self { what: Some(what), from: 1., to: 1., since: None }
    }

    /// What to draw at `now` and how much of it is there (0 to 1), when `what` should be up.
    fn at(&mut self, what: Option<T>, now: Instant, animate: bool) -> Option<(T, f32)> {
        let to = if what.is_some() { 1. } else { 0. };
        if what.is_some() {
            self.what = what;
        }
        let value = |s: &Self| s.since.map_or(s.to, |t| motion::fade(s.from, s.to, now.saturating_duration_since(t), SHOW, animate));
        if to != self.to {
            (self.from, self.to, self.since) = (value(self), to, Some(now));
        }
        let v = value(self);
        if v == to {
            self.since = None;
            if to == 0. {
                self.what = None;
            }
        }
        self.what.clone().map(|w| (w, v))
    }

    /// [`Self::at`] for the frame being drawn, and the next one while it moves.
    pub(super) fn frame(&mut self, what: Option<T>, window: &Window) -> Option<(T, f32)> {
        let shown = self.at(what, Instant::now(), crate::settings::animations());
        if self.since.is_some() {
            window.request_animation_frame();
        }
        shown
    }
}

/// The two halves as they are shown: the names in them, and which one the dragged tab takes.
#[derive(Clone)]
pub(super) struct Halves {
    dragged: String,
    stays: String,
    first: bool,
}

/// The edge `at` is over, in a folder that begins at `start` and is `size` long: the first pane's (`Some(true)`), the second one's
/// (`Some(false)`) or none. `reversed`: the first pane stands at the far end (right to left).
fn edge_at(at: f32, start: f32, size: f32, reversed: bool) -> Option<bool> {
    let share = (at - start) / size;
    if !(0. ..=1.).contains(&share) {
        return None;
    }
    let near = share < EDGE;
    (near || share > 1. - EDGE).then_some(near != reversed)
}

/// [`edge_at`] for the pointer in the folder's area `b`: its sides, or with the panes one above the other its top and bottom.
fn edge_over(at: Point<Pixels>, b: Bounds<Pixels>, cx: &App) -> Option<bool> {
    if cx.global::<crate::settings::Settings>().dual_pane_vertical {
        edge_at(f32::from(at.x), f32::from(b.left()), f32::from(b.size.width), gpui::layout_rtl())
    } else {
        edge_at(f32::from(at.y), f32::from(b.top()), f32::from(b.size.height), false)
    }
}

/// The tab that a dragged tab joins: of the others, the one used last that is not Settings alone, and Settings only when there is no
/// other. `dragged`: its index, none for a tab of another window. WHY not the tab in front: the press that starts a drag brings the
/// dragged tab itself to the front, and Settings can stand there. WHY not simply the one used last: a folder dragged after a look at
/// Settings is meant for the folder before them (whoever wants Settings there drags their tab). `order` is [`recent_order`]'s.
fn partner_of(dragged: Option<usize>, order: &[usize], settings_alone: impl Fn(usize) -> bool) -> Option<usize> {
    let others = || order.iter().copied().filter(|i| Some(*i) != dragged);
    others().find(|i| !settings_alone(*i)).or_else(|| others().next())
}

/// The split shown in the other window a dragged tab is over, if it is over an edge there.
pub(super) fn split_in_other_window(cx: &App) -> Option<(WeakEntity<Workspace>, TabSplit)> {
    let over = cx.try_global::<TabDragPopupHost>()?.hovered_target.clone()?;
    let to = over.upgrade()?.read(cx).tab_split?;
    Some((over, to))
}

/// Whether the dragged tab is over another window, or shown in its tab bar.
fn over_other_window(cx: &App) -> bool {
    cx.try_global::<TabDragPopupHost>().is_some_and(|h| h.hovered_target.is_some() || h.snapped.is_some())
}

/// The place among the tabs where a dragged tab named `title` would go. `narrow`: the column of tabs is folded to its icons.
pub(super) fn landing_slot(title: SharedString, narrow: bool, p: &Palette) -> Div {
    h_flex()
        .flex_shrink_0()
        .overflow_hidden()
        .px_3()
        .gap_2()
        .items_center()
        .rounded(theme::RADIUS)
        .bg(p.accent.opacity(0.18))
        .border_1()
        .border_dashed()
        .border_color(p.accent)
        .text_sm()
        .text_color(p.text)
        .when(narrow, |d| d.px_0().justify_center())
        .child(Icon::new(L::Plus).size(icon::SM).text_color(p.accent))
        .when(!narrow, |d| d.child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(title)))
}

impl Workspace {
    /// A tab dragged over the folder: finds the edge it is over, so that the half it would take is shown.
    pub(super) fn tab_split_over(&mut self, ev: &DragMoveEvent<TabDrag>, cx: &mut Context<Self>) {
        let ix = ev.drag(cx).ix;
        let (at, b) = (ev.event.position, ev.bounds);
        // (the window the drag began in hears every move, also over another window that lies on top of it)
        let here = b.contains(&at) && !over_other_window(cx);
        let to = here.then(|| self.tab_split_at(Some(ix), at, b, cx)).flatten();
        if self.tab_drag_here != here {
            self.tab_drag_here = here;
            cx.notify();
        }
        self.show_tab_split(to, cx);
    }

    /// A tab of another window is over this one, at `at`. On an edge of the folder it would join the tab in front, or with Settings there
    /// the folder used before them.
    pub(super) fn tab_split_over_from_outside(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let area = self.list_area.get();
        let can_split = cx.try_global::<TabDragPopupHost>().is_some_and(|h| h.can_split);
        let to = (can_split && area.contains(&at)).then(|| self.tab_split_at(None, at, area, cx)).flatten();
        self.show_tab_split(to, cx);
    }

    fn show_tab_split(&mut self, to: Option<TabSplit>, cx: &mut Context<Self>) {
        if self.tab_split != to {
            self.tab_split = to;
            cx.notify();
        }
    }

    /// Whether tab `i` shows Settings and nothing beside them.
    fn settings_alone(&self, i: usize, cx: &App) -> bool {
        self.tabs.get(i).is_some_and(|t| t.right.is_none() && matches!(t.left.read(cx).location(), Location::Settings))
    }

    /// Whether a tab other than `but` shows Settings in one of its panes: a window has them once (issue 281).
    fn settings_in_a_tab(&self, but: Option<usize>, cx: &App) -> bool {
        self.tabs.iter().enumerate().any(|(i, t)| Some(i) != but && t.shows_settings(cx))
    }

    /// Where a tab let go of at `at` goes, with the folder in `b`. `dragged`: its index, none for a tab of another window. The Open / Save
    /// window stays single, and a tab that has two panes itself cannot become one.
    fn tab_split_at(&mut self, dragged: Option<usize>, at: Point<Pixels>, b: Bounds<Pixels>, cx: &App) -> Option<TabSplit> {
        let first = edge_over(at, b, cx)?;
        let settings = match dragged {
            Some(ix) => self.tabs.get(ix).filter(|t| t.right.is_none()).map(|_| self.settings_alone(ix, cx))?,
            None => cx.try_global::<TabDragPopupHost>().is_some_and(|h| h.settings),
        };
        // (Settings of another window where this one has its own: letting go brings those to the front, as it does over the tabs)
        if self.picker.is_some() || settings && self.settings_in_a_tab(dragged, cx) {
            return None;
        }
        let order = recent_order(&self.tab_uses());
        partner_of(dragged, &order, |i| self.settings_alone(i, cx)).map(|partner| TabSplit { partner, first })
    }

    /// Tab `ix` was let go of over an edge: it becomes a pane of the tab it joins, with its history and selection, and has the focus.
    pub(super) fn split_with_tab(&mut self, ix: usize, to: TabSplit, window: &mut Window, cx: &mut Context<Self>) {
        let TabSplit { partner, first } = to;
        // (the indexes are from the last move of the pointer: a tab may have closed since, its drive pulled out)
        if ix == partner || ix >= self.tabs.len() || partner >= self.tabs.len() || self.tabs[ix].right.is_some() {
            return;
        }
        let dragged = self.tabs.remove(ix).left;
        let partner = if ix < partner { partner - 1 } else { partner };
        self.add_pane(dragged, TabSplit { partner, first }, window, cx);
    }

    /// A tab of another window, showing `loc`, was let go of over an edge of this one: it becomes a pane here. As a tab does that goes to
    /// another window, it opens its folder anew. Where it cannot be a pane any more, it becomes a tab, so it is never lost.
    pub(super) fn split_with_place(&mut self, loc: Location, to: TabSplit, window: &mut Window, cx: &mut Context<Self>) {
        // (a tab may have closed since the last move of the pointer, or Settings been opened here)
        if self.picker.is_some() || to.partner >= self.tabs.len() || matches!(loc, Location::Settings) && self.settings_in_a_tab(None, cx) {
            return self.open_tab(loc, window, cx);
        }
        let view = self.new_view(loc, window, cx);
        self.add_pane(view, to, window, cx);
    }

    /// `view` becomes a pane of the tab `to` names, and has the focus. With two panes there already it takes the place of the one on its
    /// side, which goes on as a tab of its own right after this one, with its history and selection: nothing that was open is closed.
    fn add_pane(&mut self, view: Entity<FolderView>, to: TabSplit, window: &mut Window, cx: &mut Context<Self>) {
        let TabSplit { partner, first } = to;
        let tab = &mut self.tabs[partner];
        let second = tab.right.take();
        let (stays, leaves) = match second {
            Some(second) if first => (second, Some(tab.left.clone())),
            second => (tab.left.clone(), second),
        };
        (tab.left, tab.right) = if first { (view, Some(stays)) } else { (stays, Some(view)) };
        tab.right_active = !first;
        // (a comparison of the two panes ends with the pair)
        for v in [Some(&tab.left), tab.right.as_ref()].into_iter().flatten() {
            v.update(cx, |v, _| {
                v.leave_split();
                v.dual = true;
            });
        }
        if let Some(leaves) = leaves {
            leaves.update(cx, |v, _| v.leave_split());
            let at = beside_slot::<()>(&self.pinned_flags(), &[], partner, &());
            self.tabs.insert(at, Tab::new(leaves));
        }
        self.tab_scrolled_to = None;
        self.activate(partner, window, cx);
        cx.notify();
    }

    /// Forgets where a dragged tab was once the drag is over: one that ended elsewhere, or with Escape, sends no last move.
    pub(super) fn end_tab_drag_hints(&mut self, cx: &App) {
        if !cx.has_active_drag() {
            self.tab_drag_here = false;
            self.tab_split = None;
        }
    }

    fn halves(&self, cx: &App) -> Option<Halves> {
        let TabSplit { partner, first } = self.tab_split.filter(|_| cx.has_active_drag())?;
        let name = |i: usize| self.tabs.get(i).map(|t| t.name.clone().unwrap_or_else(|| t.left.read(cx).title(cx)));
        // (a tab of this window is in front while it is dragged; another window's brings its name along)
        let dragged = if self.ext_tab_drag_over { cx.try_global::<TabDragPopupHost>()?.title.to_string() } else { name(self.active)? };
        // (with two panes there, the one that stays: the other gives its place to the dragged tab)
        let stays = match self.tabs.get(partner).and_then(|t| t.right.as_ref().map(|right| if first { right } else { &t.left })) {
            Some(stays) => stays.read(cx).title(cx),
            None => name(partner)?,
        };
        Some(Halves { dragged, stays, first })
    }

    /// The light over the folder while a tab is held over it.
    pub(super) fn render_tab_wash(&mut self, p: &Palette, window: &Window, cx: &App) -> Option<Div> {
        let on = (self.ext_tab_drag_over || self.tab_drag_here) && cx.has_active_drag();
        let ((), t) = self.wash_shown.frame(on.then_some(()), window)?;
        Some(div().absolute().inset_0().bg(p.selection.opacity(t)))
    }

    /// The two halves shown over the folder while a tab is held over an edge: the one it would take in the accent colour, and the
    /// other with the name of the folder that will stand there (what is behind it is the dragged tab's own folder).
    pub(super) fn render_tab_split(&mut self, p: &Palette, window: &Window, cx: &App) -> Option<Div> {
        let halves = self.halves(cx);
        let (Halves { dragged, stays, first }, t) = self.split_shown.frame(halves, window)?;
        let side_by_side = cx.global::<crate::settings::Settings>().dual_pane_vertical;
        let half = |text: String, lit: bool| {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                // (opaque: the palette's own lets the window's material through, and here the list behind it)
                .bg(Hsla { a: 1., ..p.content_bg })
                .text_color(if lit { p.text } else { p.text_secondary })
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(text))
                .when(lit, |d| d.relative().child(div().absolute().inset_0().bg(p.accent.opacity(0.18)).border_2().border_color(p.accent)))
        };
        let (a, b) = if first { (half(dragged, true), half(stays, false)) } else { (half(stays, false), half(dragged, true)) };
        Some(div().absolute().inset_0().flex().when(!side_by_side, |d| d.flex_col()).opacity(t).child(a).child(b))
    }

    /// The place after the last tab for a tab of another window that would become a tab here: its name, and how far it is open (0 to 1).
    pub(super) fn landing_tab(&mut self, window: &Window, cx: &App) -> Option<(SharedString, f32)> {
        let here = self.ext_tab_drag_over && self.tab_split.is_none() && cx.has_active_drag();
        let title = here.then(|| cx.try_global::<TabDragPopupHost>().map(|h| h.title.clone())).flatten();
        self.landing_shown.frame(title, window)
    }

    /// A tab of another window has just opened here. Where a place was open for it, it stands there at once: closing the place and
    /// growing the tab from nothing would make the strip jump.
    pub(super) fn tab_landed(&mut self) {
        if std::mem::take(&mut self.landing_shown).what.is_some() {
            self.tab_anim = None;
        }
    }

    /// The tab of another window that was shown among the tabs here is pulled out again: its place stands open where it was, at once and in
    /// full, and closes as ever if the pointer has left this window. Opened anew from nothing, the strip jumped back and forth.
    pub(super) fn tab_pulled_out(&mut self, title: SharedString) {
        self.landing_shown = Shown::standing(title);
    }

    /// In the middle, what letting go does: a tab of this window goes into a new one, another window's becomes a tab here.
    pub(super) fn render_tab_whole(&mut self, p: &Palette, window: &Window, cx: &App) -> Option<Div> {
        let middle = self.tab_split.is_none() && cx.has_active_drag();
        let what = if middle && self.ext_tab_drag_over {
            Some((L::SquarePlus, t!("Yeni sekmede aç")))
        } else if middle && self.tab_drag_here && self.tabs.len() > 1 {
            // (a window's only tab stays where it is, see `detach_tab`)
            Some((L::AppWindow, t!("Yeni pencerede aç")))
        } else {
            None
        };
        let ((glyph, text), t) = self.whole_shown.frame(what, window)?;
        let label = h_flex()
            .gap_2()
            .px_4()
            .py_2()
            .rounded(theme::RADIUS)
            // (opaque, as the halves are: the list is behind it)
            .bg(Hsla { a: 1., ..p.content_bg })
            .border_1()
            .border_color(p.accent)
            .text_color(p.text)
            .child(Icon::new(glyph).size(icon::SM).text_color(p.accent))
            .child(text);
        // (near the top: in the middle the tab under the pointer would cover it; it comes down a little as it appears)
        Some(div().absolute().inset_0().flex().justify_center().items_start().pt(px(48. + 8. * t)).border_2().border_color(p.accent).opacity(t).child(label))
    }
}

#[cfg(test)]
mod tests {
    use super::{SHOW, Shown, edge_at, partner_of};
    use std::time::Instant;

    #[test]
    fn what_a_drag_shows_fades_and_keeps_what_it_was_until_it_is_gone() {
        let start = Instant::now();
        let mut s = Shown::default();
        assert_eq!(s.at(None, start, true), None);
        assert_eq!(s.at(Some(1), start, true), Some((1, 0.)));
        let (_, half) = s.at(Some(1), start + SHOW / 2, true).unwrap();
        assert!(half > 0. && half < 1.);
        // turning back half way goes on from there, still as it was last
        assert_eq!(s.at(None, start + SHOW / 2, true), Some((1, half)));
        assert!(s.at(None, start + SHOW, true).is_some_and(|(what, v)| what == 1 && v < half));
        assert_eq!(s.at(None, start + SHOW * 2, true), None);
        assert!(s.since.is_none(), "it asks for no more frames");
    }

    #[test]
    fn the_place_of_a_tab_pulled_out_again_stands_at_once_and_closes_as_ever() {
        let now = Instant::now();
        assert_eq!(Shown::standing(1).at(Some(1), now, true), Some((1, 1.)), "the pointer is still over the window");
        let mut s = Shown::standing(1);
        assert_eq!(s.at(None, now, true), Some((1, 1.)), "it has left: from full");
        assert!(s.at(None, now + SHOW / 2, true).is_some_and(|(_, v)| v > 0. && v < 1.));
        assert_eq!(s.at(None, now + SHOW * 2, true), None);
    }

    #[test]
    fn with_animations_off_it_is_there_and_gone_at_once() {
        let now = Instant::now();
        let mut s = Shown::default();
        assert_eq!(s.at(Some(1), now, false), Some((1, 1.)));
        assert_eq!(s.at(None, now, false), None);
    }

    #[test]
    fn the_edges_split_and_the_middle_does_not() {
        // a folder from 300 to 1300
        assert_eq!(edge_at(310., 300., 1000., false), Some(true));
        assert_eq!(edge_at(590., 300., 1000., false), Some(true));
        assert_eq!(edge_at(800., 300., 1000., false), None);
        assert_eq!(edge_at(1010., 300., 1000., false), Some(false));
        assert_eq!(edge_at(1300., 300., 1000., false), Some(false));
        // outside it, and before it has been laid out
        assert_eq!(edge_at(299., 300., 1000., false), None);
        assert_eq!(edge_at(1301., 300., 1000., false), None);
        assert_eq!(edge_at(0., 0., 0., false), None);
    }

    #[test]
    fn right_to_left_the_first_pane_is_at_the_right() {
        assert_eq!(edge_at(10., 0., 1000., true), Some(false));
        assert_eq!(edge_at(990., 0., 1000., true), Some(true));
        assert_eq!(edge_at(500., 0., 1000., true), None);
    }

    #[test]
    fn a_dragged_tab_joins_the_tab_used_before_it() {
        // tab 2 was pressed, so it is the one used last; tab 0 was in front until then
        assert_eq!(partner_of(Some(2), &[2, 0, 1], |_| false), Some(0));
        assert_eq!(partner_of(Some(0), &[2, 0, 1], |_| false), Some(2));
        assert_eq!(partner_of(Some(0), &[0], |_| false), None);
    }

    #[test]
    fn a_dragged_tab_passes_over_settings_to_the_folder_used_before() {
        // tab 1 was pressed, Settings (tab 2) were in front until then, and the folder (tab 0) before them
        assert_eq!(partner_of(Some(1), &[1, 2, 0], |i| i == 2), Some(0));
        // nothing but Settings next to it: the two stand side by side
        assert_eq!(partner_of(Some(0), &[0, 1], |i| i == 1), Some(1));
        // the dragged tab is never its own partner
        assert_eq!(partner_of(Some(1), &[1], |_| false), None);
    }

    #[test]
    fn the_tab_of_settings_joins_the_folder_used_before_it() {
        // Settings (tab 2) were pressed; tab 1 was in front until then
        assert_eq!(partner_of(Some(2), &[2, 1, 0], |i| i == 2), Some(1));
        // the window's only tab stays where it is
        assert_eq!(partner_of(Some(0), &[0], |i| i == 0), None);
    }

    #[test]
    fn a_tab_of_another_window_joins_the_tab_in_front_or_past_settings_the_folder_used_before() {
        // the tab in front is the one used last, and none of the tabs here is the dragged one
        assert_eq!(partner_of(None, &[0, 1], |_| false), Some(0));
        // Settings (tab 2) are in front, and of the folders tab 1 was used last
        assert_eq!(partner_of(None, &[2, 1, 0], |i| i == 2), Some(1));
        // a window with nothing but Settings
        assert_eq!(partner_of(None, &[0], |_| true), Some(0));
    }
}
