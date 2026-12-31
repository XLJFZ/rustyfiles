//! The clock's panel: what opens above the right island when its clock is clicked (`panel.rs` opens, places and closes it; this is what
//! is inside). About 340 logical px wide, on HyperGlass, in the look of the control centre's.
//!
//! Top to bottom: today's long date; the month with the buttons to the month before and after (a click on the month's name goes back to
//! today); the month grid (six rows, the week starts on the user's own first day, today filled with the accent, the days of the
//! neighbouring months dimmed, optional ISO week numbers); the time WITH SECONDS; and "Tarih ve saat ayarları", which opens Windows' page for it.
//!
//! THE EVENTS. With a published calendar's address in Settings › Dock (`cal_feed.rs`), the days with events have a dot under their
//! number, and the chosen day's events are listed under the grid (whole-day ones first, then by time; three at most and how many
//! more). Without one the panel is as before and nothing is fetched. With several addresses each calendar has a colour of its own (the
//! one written after its address, or one of ours, the first calendar's being the accent): a day has a dot for each calendar with an event on it, and each event in the list has its calendar's dot
//! (issue 3589: a lunar calendar has an event every day, and its dots hid the public holidays of the other one).
//!
//! NOT IN THIS VERSION: other time zones, alarms.
//!
//! THE KEYBOARD. The arrow keys move the chosen day (left and right a day, up and down a week), Page Up and Page Down a month, Home
//! goes to today, Escape closes. Tab visits the two month buttons, the month's name and the settings link. The arithmetic is
//! `rf_win::dock::calendar` (pure and tested); [`CalModel`] below holds the chosen day and today.
//!
//! WHAT RUNS. The seconds tick only while the panel is open: one task, ended when the panel is hidden, that wakes at each second.
//! Closed, the panel costs nothing (its window is made at the first click and kept hidden after that).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rf_ui::{Icon, IconName as L, tokens::icon};
use gpui::*;
use rf_ui::{FluentBuilder as _, h_flex, v_flex};
use rf_win::dock::calendar::{self, CalendarLocale, Date, Grid, Key};
use rf_win::dock::clock;
use rf_win::dock::panel::{self as geo, CloseCause};

use super::cal_feed::FeedDay;
use super::panel_parts::{self, Look};
use crate::glass_watch::{self, PopupGlass};
use crate::t;

/// The panel's width, logical px.
pub const WIDTH: f32 = 340.0;
const PAD: f32 = 16.0;
const CELL_H: f32 = 36.0;
const WEEK_W: f32 = 28.0;
const DATE_H: f32 = 28.0;
const NAV_H: f32 = 36.0;
const HEAD_H: f32 = 24.0;
const TIME_H: f32 = 52.0;
const LINK_H: f32 = 40.0;
const GAP: f32 = 8.0;
/// A line of one of Windows' additional clocks, under the time.
const OTHER_H: f32 = 22.0;
/// The events of the chosen day: this many lines at most, each this tall (`cal_feed.rs`; only with a calendar's address).
const AGENDA_LINES: usize = 3;
const AGENDA_LINE_H: f32 = 22.0;
const AGENDA_H: f32 = AGENDA_LINES as f32 * AGENDA_LINE_H + AGENDA_LINE_H;
/// The widths in a line of the list: the time's, the place's at most, and the calendar's dot.
const WHEN_W: f32 = 52.0;
const PLACE_W: f32 = 90.0;
const DOT: f32 = 4.0;
/// The panel's text size.
const TEXT: f32 = 13.0;

/// The dots under a day's number: this many calendars at most (more would not fit in the day's circle).
const MAX_DOTS: usize = 3;

/// The calendars with an event on each day, in the setting's order.
fn marks(days: &[FeedDay]) -> HashMap<Date, Vec<usize>> {
    let mut out: HashMap<Date, Vec<usize>> = HashMap::new();
    for d in days {
        let day = &d.event.day;
        if let Some(date) = Date::new(chrono::Datelike::year(day), chrono::Datelike::month(day) as u8, chrono::Datelike::day(day) as u8) {
            out.entry(date).or_default().extend(&d.feeds);
        }
    }
    for feeds in out.values_mut() {
        feeds.sort_unstable();
        feeds.dedup();
    }
    out
}

/// The colours of the calendars after the first: orange, green, purple, red, blue (the app's tag colours).
const FEED_COLOURS: [u32; 5] = [0xFF9F0A, 0x30D158, 0xBF5AF2, 0xFF453A, 0x0A84FF];

/// The colour of each calendar, in the setting's order: the one the user wrote (`chosen`), else the accent for the first and the next
/// of [`FEED_COLOURS`] for the others, without those that look like the accent or like a chosen one. With more calendars than colours
/// they start over.
fn feed_colours(chosen: &[Option<u32>], accent: Hsla) -> Vec<Hsla> {
    let alike = |a: Hsla, b: Hsla| {
        let turn = (a.h - b.h).abs();
        a.s > 0.3 && b.s > 0.3 && turn.min(1.0 - turn) < 0.06
    };
    let own = |c: u32| Hsla::from(rgb(c));
    let mut free: Vec<Hsla> = FEED_COLOURS.into_iter().map(own).collect();
    free.retain(|c| !alike(*c, accent) && !chosen.iter().flatten().any(|o| alike(*c, own(*o))));
    let mut next = free.iter().copied().cycle();
    chosen
        .iter()
        .enumerate()
        .map(|(i, c)| match c {
            Some(c) => own(*c),
            None if i == 0 => accent,
            None => next.next().unwrap_or(accent),
        })
        .collect()
}

/// The lines each event of the list gets, of the `room` there is: one each, and what is left goes one by one to those whose text needs
/// more (`needed`), so a long title is shown whole on a day with room for it instead of being cut (issue 3589).
fn share_lines(needed: &[usize], room: usize) -> Vec<usize> {
    let mut lines = vec![1; needed.len()];
    for _ in needed.len()..room {
        let short = lines.iter_mut().zip(needed).filter(|(has, needs)| **has < **needs).min_by_key(|(has, _)| **has);
        match short {
            Some((has, _)) => *has += 1,
            None => break,
        }
    }
    lines
}

/// How many lines a text of the list takes at this width, logical px.
fn lines_of(text: &str, width: f32, window: &Window) -> usize {
    let text: SharedString = text.to_string().into();
    let run = window.text_style().to_run(text.len());
    let shaped = window.text_system().shape_text(text, px(TEXT), &[run], Some(px(width)), None);
    shaped.map_or(1, |lines| lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum::<usize>().max(1))
}

fn dot(colour: Hsla) -> Div {
    div().size(px(DOT)).flex_shrink_0().rounded_full().bg(colour)
}

/// The panel's height, logical px: the same whatever the month, as the grid always has six rows; a line more for each of Windows'
/// additional clocks that is on (issue 767).
pub fn height() -> f32 {
    let others = clock::other_clocks().len() as f32;
    let agenda = if super::cal_feed::has_feed() { AGENDA_H + GAP } else { 0.0 };
    2.0 * PAD + DATE_H + NAV_H + HEAD_H + 6.0 * CELL_H + TIME_H + LINK_H + 4.0 * GAP + others * OTHER_H + agenda
}

pub fn size() -> (f32, f32) {
    (WIDTH, height())
}

/// The language of the names.
fn calendar_lang(lang: crate::i18n::Lang) -> CalendarLocale {
    match lang {
        crate::i18n::Lang::System => CalendarLocale::System,
        crate::i18n::Lang::Tr => CalendarLocale::Turkish,
        crate::i18n::Lang::En => CalendarLocale::English,
        tag @ crate::i18n::Lang::Other(_) => CalendarLocale::Named(tag.code()),
    }
}

/// The chosen day and today: what the keys and the buttons change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalModel {
    pub chosen: Date,
    pub today: Date,
}

impl CalModel {
    pub fn new(today: Date) -> CalModel {
        CalModel { chosen: today, today }
    }

    /// A key of the grid.
    pub fn key(&mut self, key: Key) {
        self.chosen = calendar::key_target(self.chosen, key, self.today);
    }

    /// The month before (-1) or after (+1) the chosen day's.
    pub fn step_month(&mut self, n: i32) {
        self.chosen = self.chosen.add_months(n);
    }

    /// Whether the month button can go that way (the panel's years end at January 1900 and December 2100).
    pub fn can_step(&self, n: i32) -> bool {
        self.chosen.add_months(n).year != self.chosen.year || self.chosen.add_months(n).month != self.chosen.month
    }

    pub fn go_today(&mut self) {
        self.chosen = self.today;
    }

    pub fn pick(&mut self, d: Date) {
        self.chosen = d.clamped();
    }

    /// The date changed under the open panel (midnight): a panel that was showing today keeps showing today.
    pub fn new_day(&mut self, today: Date) {
        if self.chosen == self.today {
            self.chosen = today;
        }
        self.today = today;
    }

    pub fn grid(&self, first_dow: u8) -> Grid {
        calendar::month_grid(self.chosen.year, self.chosen.month, first_dow, Some(self.today))
    }
}

/// Milliseconds to the next full second (at least 1, so a timer set from it never shows the old second).
pub fn ms_to_next_second(millisecond: u16) -> u64 {
    (1000 - u64::from(millisecond.min(999))).max(1)
}

pub struct CalView {
    hwnd: isize,
    popup: Option<PopupGlass>,
    _watch: Option<Task<()>>,
    /// On the screen or easing out (false while hidden: nothing is built then).
    shown: bool,
    closing: bool,
    anim: Option<(Instant, bool)>,
    focus: FocusHandle,
    stops: RefCell<HashMap<(&'static str, usize), FocusHandle>>,
    model: CalModel,
    first_dow: u8,
    labels: calendar::LocalizedLabels,
    /// The user's time pattern with seconds, and the AM / PM words, read when the panel opens.
    pattern: String,
    am: String,
    pm: String,
    /// Windows' enabled additional clocks, read once when the panel opens rather than on every render frame.
    other_clocks: Vec<clock::OtherClock>,
    /// The seconds' ticker; it exists only while the panel is open.
    _tick: Option<Task<()>>,
    /// The day under the pointer (cell index in the grid). The hover look comes from this state and a repaint at once: a style-only
    /// hover waited for the next tick of the seconds (up to a second or two) before it showed.
    hot_day: Option<usize>,
    /// A part of a wheel notch not used yet (a touchpad turns in small parts).
    wheel_rest: f32,
}

impl CalView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        CalView {
            hwnd: crate::look::window::hwnd_of(window),
            popup: None,
            _watch: None,
            shown: false,
            closing: false,
            anim: None,
            focus: cx.focus_handle(),
            hot_day: None,
            wheel_rest: 0.0,
            stops: RefCell::new(HashMap::new()),
            model: CalModel::new(calendar::today()),
            first_dow: 0,
            labels: calendar::LocalizedLabels::default(),
            pattern: "HH:mm:ss".into(),
            am: "AM".into(),
            pm: "PM".into(),
            other_clocks: Vec::new(),
            _tick: None,
        }
    }

    fn stop(&self, key: &'static str, i: usize, cx: &mut Context<Self>) -> FocusHandle {
        self.stops.borrow_mut().entry((key, i)).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone()
    }

    // ------------------------------------------------------------------ opening and closing (called by panel.rs)

    /// About to be shown: today, the user's week and time pattern, and the ticker for the seconds.
    pub fn on_open(&mut self, _dark: bool, _window: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        self.closing = false;
        self.anim = Some((Instant::now(), true));
        self.model = CalModel::new(calendar::today());
        self.first_dow = calendar::first_day_of_week();
        self.labels = calendar::LocalizedLabels::default();
        self.pattern = calendar::long_time_pattern();
        let f = clock::system_formats();
        self.am = f.am;
        self.pm = f.pm;
        self.other_clocks = clock::other_clocks();
        self.start_ticker(cx);
        cx.notify();
    }

    /// The button was pressed again while the panel was shrinking back into its island (`grow_host.rs`): the motion turns round and the
    /// panel is open again as it was (the month the user turned to stays).
    pub fn on_reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        self.closing = false;
        self.anim = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn on_shown(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_none() && self.shown {
            // an island growing into this panel: its glass is a shape in the window that the growth moves (grow_host.rs)
            self.popup = Some(match super::grow_host::shape_for_attach(super::panel::CALENDAR, cx) {
                Some((shape, radius)) => PopupGlass::start_dock_panel_shaped(self.hwnd, dark, shape, radius),
                None => PopupGlass::start_island_panel(self.hwnd, dark),
            });
            self._watch = Some(glass_watch::watch(cx, |this: &mut Self| this.popup.as_mut()));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn on_close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.closing = true;
        self.anim = Some((Instant::now(), false));
        cx.notify();
    }

    /// Hidden: the glass comes off and the ticker ends.
    pub fn on_hidden(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.shown = false;
        self.anim = None;
        self.popup = None;
        self._watch = None;
        self._tick = None;
        self.hot_day = None;
        self.wheel_rest = 0.0;
        cx.notify();
    }

    /// One task that wakes at each second while the panel is open, and ends when it is not.
    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        self._tick = Some(cx.spawn(async move |this, cx| {
            loop {
                let wait = ms_to_next_second(clock::local_time().millisecond) + 5;
                cx.background_executor().timer(Duration::from_millis(wait)).await;
                let alive = this.update(cx, |me, cx| {
                    if !me.shown {
                        return false;
                    }
                    me.model.new_day(calendar::today());
                    cx.notify();
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        }));
    }

    // ------------------------------------------------------------------ doing things (each is the user's own click or key)

    fn live(&self) -> bool {
        self.shown && !self.closing
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        if !self.live() {
            return;
        }
        self.closing = true;
        panel_parts::open_uri("ms-settings:dateandtime");
        cx.defer(|cx| super::panel::close(CloseCause::Chosen, cx));
    }

    fn time_text(&self) -> String {
        clock::format_pattern(&self.pattern, &clock::local_time(), &self.am, &self.pm)
    }

    /// Windows' additional clocks, a line each: the clock's name, and its time without the seconds (and the day, when it is another
    /// day there).
    fn render_others(&self, look: &Look) -> Vec<AnyElement> {
        if self.other_clocks.is_empty() {
            return Vec::new();
        }
        let today = clock::local_time();
        let short = self.pattern.replace(":ss", "").replace(".ss", "");
        self.other_clocks
            .iter()
            .filter_map(|c| {
                let t = c.now()?;
                let mut when = clock::format_pattern(&short, &t, &self.am, &self.pm);
                if (t.year, t.month, t.day) != (today.year, today.month, today.day) {
                    when = format!("{when}  {:02}.{:02}", t.day, t.month);
                }
                Some(
                    h_flex()
                        .h(px(OTHER_H))
                        .flex_shrink_0()
                        .justify_between()
                        .items_center()
                        .px_2()
                        .child(div().text_color(look.pal.text_secondary().hsla()).truncate().child(c.name.clone()))
                        .child(div().child(when))
                        .into_any_element(),
                )
            })
            .collect()
    }

    // ------------------------------------------------------------------ drawing the parts

    /// The wheel over the days turns the months, as it does in Windows' own calendar: down is later, a notch is a month.
    fn wheel(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let lines = match ev.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
        };
        let notches = rf_win::appvolume::take_notches(&mut self.wheel_rest, rf_win::appvolume::notches_of_lines(lines, rf_win::appvolume::wheel_lines()));
        cx.stop_propagation();
        if notches != 0 && self.model.can_step(-notches) {
            self.model.step_month(-notches);
            cx.notify();
        }
    }

    fn render_nav(&self, look: &Look, labels: &calendar::LocalizedLabels, cx: &mut Context<Self>) -> AnyElement {
        let (prev_ok, next_ok) = (self.model.can_step(-1), self.model.can_step(1));
        let (prev_focus, title_focus, next_focus) = (self.stop("cal-prev", 0, cx), self.stop("cal-title", 0, cx), self.stop("cal-next", 0, cx));
        let (hover, pressed, ring) = (look.pal.hover_fill().hsla(), look.pal.pressed_fill().hsla(), look.accent);
        let title = rf_ui::a11y::button(div().id("cal-title"), t!("Bugüne dön"))
            .flex_1()
            .min_w_0()
            .h(px(NAV_H - 4.0))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_2()
            .border_color(transparent_black())
            .cursor_pointer()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .track_focus(&title_focus)
            .focus_visible(move |s| s.border_color(ring))
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(pressed))
            .tooltip(move |_, cx| rf_ui::tooltip::label(t!("Bugüne dön"), cx))
            .child(labels.month_title().to_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                this.model.go_today();
                cx.notify();
            }));
        h_flex()
            .h(px(NAV_H))
            .flex_shrink_0()
            .items_center()
            .gap(px(4.))
            .child(title)
            .child(
                panel_parts::round_button("cal-prev", L::ChevronLeft, 32.0, look, Some(&prev_focus), Some(t!("Önceki ay")), prev_ok).on_click(cx.listener(|this, _, _, cx| {
                    this.model.step_month(-1);
                    cx.notify();
                })),
            )
            .child(
                panel_parts::round_button("cal-next", L::ChevronRight, 32.0, look, Some(&next_focus), Some(t!("Sonraki ay")), next_ok).on_click(cx.listener(|this, _, _, cx| {
                    this.model.step_month(1);
                    cx.notify();
                })),
            )
            .into_any_element()
    }

    fn render_grid(&self, look: &Look, labels: &calendar::LocalizedLabels, cx: &mut Context<Self>) -> AnyElement {
        let secondary = look.pal.text_secondary().hsla();
        let hover = look.pal.hover_fill().hsla();
        let mut heads = h_flex().w_full().h(px(HEAD_H)).flex_shrink_0();
        let show_weeks = cx.global::<crate::settings::Settings>().dock_calendar_weeks;
        // A fixed gutter leaves the seven day columns aligned and their keyboard and hover indices unchanged.
        let week_label = |text: String| {
            div().w(px(WEEK_W)).flex_shrink_0().flex().items_center().justify_center()
                .text_size(px(11.)).text_color(secondary).font_weight(FontWeight::SEMIBOLD).child(text)
        };
        if show_weeks {
            heads = heads.child(week_label("ISO".to_owned()));
        }
        for wd in calendar::column_weekdays(self.first_dow) {
            heads = heads.child(div().flex_1().min_w_0().flex().items_center().justify_center().text_xs().text_color(secondary).child(labels.day_short(wd).to_owned()));
        }
        let mut rows = v_flex().w_full().flex_shrink_0().child(heads);
        let grid = self.model.grid(self.first_dow);
        // the days of the grid that have an event: a dot under the number for each calendar
        let marked = match (grid.first().and_then(|r| r.first()), grid.last().and_then(|r| r.last())) {
            (Some(a), Some(b)) if super::cal_feed::has_feed() => marks(&super::cal_feed::events(a.date, b.date)),
            _ => Default::default(),
        };
        let several = super::cal_feed::several();
        let colours = feed_colours(&super::cal_feed::colours(), look.accent);
        for (r, row) in grid.iter().enumerate() {
            let mut line = h_flex().w_full().h(px(CELL_H)).flex_shrink_0();
            if show_weeks {
                line = line.child(week_label(format!("{:02}", calendar::row_iso_week(row))));
            }
            for (c, cell) in row.iter().enumerate() {
                let date = cell.date;
                let chosen = date == self.model.chosen && !cell.today;
                let (text, fill) = if cell.today {
                    (look.on_accent, Some(look.accent))
                } else if cell.in_month {
                    (look.pal.text().hsla(), None)
                } else {
                    (secondary.opacity(0.55), None)
                };
                let ring = look.accent;
                let idx = r * 7 + c;
                let is_hot = self.hot_day == Some(idx);
                line = line.child(
                    rf_ui::a11y::option(div().id(("cal-day", r * 7 + c)), date.day.to_string(), date == self.model.chosen)
                        .flex_1()
                        .min_w_0()
                        .h(px(CELL_H))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            div()
                                .size(px(CELL_H - 4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .border_2()
                                .border_color(if chosen { ring } else { transparent_black() })
                                .text_size(px(13.))
                                .text_color(text)
                                .when_some(fill, |d, f| d.bg(f).font_weight(FontWeight::SEMIBOLD))
                                .when(is_hot && fill.is_none(), move |d| d.bg(hover))
                                .when(is_hot, |d| d.shadow_md())
                                .relative()
                                .child(date.day.to_string())
                                .when_some(marked.get(&date), |d, feeds| {
                                    // on today's accent fill the colours could not be told from it: they stand on a small plate there
                                    let plate = cell.today && several;
                                    let dots = feeds.iter().take(MAX_DOTS).map(|f| {
                                        dot(if cell.today && !several { look.on_accent } else { colours.get(*f).copied().unwrap_or(look.accent) })
                                    });
                                    let dots = h_flex().gap(px(2.)).children(dots).when(plate, |d| d.p(px(1.)).rounded_full().bg(look.on_accent));
                                    d.child(h_flex().absolute().bottom(px(if plate { 2. } else { 3. })).left_0().right_0().justify_center().child(dots))
                                }),
                        )
                        .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                            let next = if *on { Some(idx) } else if this.hot_day == Some(idx) { None } else { this.hot_day };
                            if this.hot_day != next {
                                this.hot_day = next;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.model.pick(date);
                            cx.notify();
                        })),
                );
            }
            rows = rows.child(line);
        }
        rows.into_any_element()
    }

    /// The chosen day's events (only with a calendar's address): its calendar's dot (with several addresses), "Tüm gün" or the time,
    /// the title, the place in grey.
    fn render_agenda(&self, look: &Look, window: &Window) -> Option<AnyElement> {
        if !super::cal_feed::has_feed() {
            return None;
        }
        let secondary = look.pal.text_secondary().hsla();
        let day = super::cal_feed::events(self.model.chosen, self.model.chosen);
        let mut col = v_flex().h(px(AGENDA_H)).flex_shrink_0().overflow_hidden();
        if day.is_empty() {
            col = col.child(div().h(px(AGENDA_LINE_H)).flex().items_center().text_color(secondary).child(t!("Etkinlik yok")));
        }
        let several = super::cal_feed::several();
        let colours = feed_colours(&super::cal_feed::colours(), look.accent);
        let needed: Vec<usize> = day
            .iter()
            .take(AGENDA_LINES)
            .map(|d| {
                let place = if d.event.location.is_empty() { 0.0 } else { PLACE_W + GAP };
                let title = WIDTH - 2.0 * PAD - WHEN_W - GAP - place - if several { DOT + GAP } else { 0.0 };
                let place_lines = if d.event.location.is_empty() { 1 } else { lines_of(&d.event.location, PLACE_W, window) };
                lines_of(&d.event.summary, title, window).max(place_lines)
            })
            .collect();
        // (the last line says how many more there are, when there are more)
        let room = if day.len() > AGENDA_LINES { AGENDA_LINES } else { AGENDA_LINES + 1 };
        for (FeedDay { feeds, event: o }, lines) in day.iter().zip(share_lines(&needed, room)) {
            let when = o.time.map_or_else(|| t!("Tüm gün").to_string(), |t| t.format("%H:%M").to_string());
            col = col.child(
                h_flex()
                    .items_start()
                    .flex_shrink_0()
                    .max_h(px(lines as f32 * AGENDA_LINE_H))
                    .overflow_hidden()
                    .line_height(px(AGENDA_LINE_H))
                    .gap_2()
                    .min_w_0()
                    .when(several, |d| {
                        // one under the other, so that the times stay in one column
                        let dots = feeds.iter().take(MAX_DOTS).map(|f| dot(colours.get(*f).copied().unwrap_or(look.accent)));
                        d.child(v_flex().h(px(AGENDA_LINE_H)).flex_shrink_0().justify_center().gap(px(2.)).children(dots))
                    })
                    .child(div().w(px(WHEN_W)).flex_shrink_0().text_color(secondary).child(when))
                    .child(div().flex_1().min_w_0().line_clamp(lines).text_ellipsis().child(o.summary.clone()))
                    .when(!o.location.is_empty(), |d| {
                        d.child(div().max_w(px(PLACE_W)).flex_shrink_0().line_clamp(lines).text_ellipsis().text_color(secondary).child(o.location.clone()))
                    }),
            );
        }
        if day.len() > AGENDA_LINES {
            col = col.child(div().h(px(AGENDA_LINE_H)).flex().items_center().text_color(secondary).child(t!("+{n} daha").replace("{n}", &(day.len() - AGENDA_LINES).to_string())));
        }
        Some(col.into_any_element())
    }

    fn render_link(&self, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.stop("cal-settings", 0, cx);
        let (hover, pressed, ring) = (look.pal.hover_fill().hsla(), look.pal.pressed_fill().hsla(), look.accent);
        let secondary = look.pal.text_secondary().hsla();
        rf_ui::a11y::link(h_flex().id("cal-settings"), t!("Tarih ve saat ayarları"))
            .h(px(LINK_H))
            .flex_shrink_0()
            .px(px(10.))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .border_2()
            .border_color(transparent_black())
            .bg(look.pal.field_fill().hsla())
            .cursor_pointer()
            .text_sm()
            .track_focus(&focus)
            .focus_visible(move |s| s.border_color(ring))
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(pressed))
            .child(div().flex_1().min_w_0().truncate().child(t!("Tarih ve saat ayarları")))
            .child(Icon::new(L::ExternalLink).size(icon::SM).text_color(secondary))
            .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx)))
            .into_any_element()
    }
}

impl Render for CalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // hidden: nothing to build
        if !self.shown {
            return div().size_full().into_any_element();
        }
        let pal = super::panel::palette(cx);
        let look = Look::of(pal);
        let lang = calendar_lang(cx.global::<crate::settings::Settings>().language);
        self.labels.update(lang, self.model.chosen.year, self.model.chosen.month, self.model.today);
        let labels = &self.labels;
        // The island's glass is growing into this panel (`grow_host.rs`): the motion decides what is seen, the 120 ms easing stays out of it.
        let grown = super::grow_host::view_frame(super::panel::CALENDAR, window, cx);
        let fill = glass_watch::dock_panel_fill(look.dark, grown.map_or_else(|| self.popup.as_ref().is_none_or(|g| g.fallback()), |g| g.plain));
        let frame = match (self.anim, grown) {
            (_, Some(_)) | (None, None) => geo::Frame { opacity: 1.0, drop_px: 0.0, done: true },
            (Some((t, opening)), None) => geo::frame(t.elapsed().as_millis() as u32, opening, crate::settings::animations()),
        };
        if !frame.done || grown.is_some_and(|g| g.moving) {
            window.request_animation_frame();
        }

        let body = v_flex()
            .size_full()
            .p(px(PAD))
            .gap(px(GAP))
            .opacity(frame.opacity)
            .mt(px(frame.drop_px))
            .child(div().h(px(DATE_H)).flex_shrink_0().flex().items_center().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(labels.long_date().to_owned()))
            .child(v_flex().id("cal-month").flex_shrink_0().gap(px(GAP)).on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.wheel(ev, cx))).child(self.render_nav(&look, labels, cx)).child(self.render_grid(&look, labels, cx)))
            .children(self.render_agenda(&look, window))
            .child(
                div()
                    .h(px(TIME_H))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(30.))
                    .font_weight(FontWeight::LIGHT)
                    .text_color(look.pal.text().hsla())
                    .child(self.time_text()),
            )
            .children(self.render_others(&look))
            .child(self.render_link(&look, cx));
        let font = super::host::dock_font(cx);
        div()
            .id("calendar-panel")
            .relative()
            .size_full()
            .when_some(font, |d, f| d.font_family(f))
            .when(grown.is_none(), |d| d.bg(fill))
            .children(grown.map(|g| super::grow_view::wash(&g, fill)))
            .children(grown.and_then(|g| super::grow_view::hairline(&g, look.pal)))
            .text_color(look.pal.text().hsla())
            .text_size(px(TEXT))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let key = ev.keystroke.key.as_str();
                if key == "escape" {
                    cx.stop_propagation();
                    cx.defer(|cx| super::panel::close(CloseCause::Escape, cx));
                } else if key == "tab" {
                    cx.stop_propagation();
                    if ev.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                } else if let Some(k) = Key::from_name(key) {
                    cx.stop_propagation();
                    this.model.key(k);
                    cx.notify();
                }
            }))
            .child(match grown {
                Some(g) => super::grow_view::body(&g, body).into_any_element(),
                None => body.into_any_element(),
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // (not `use super::*`: that would bring GPUI's own `test` attribute in and take the place of the built-in one)
    use super::{CalModel, FeedDay, calendar_lang, feed_colours, height, marks, ms_to_next_second, share_lines};
    use rf_win::dock::calendar::{CalendarLocale, Date, Key};

    fn d(y: i32, m: u8, day: u8) -> Date {
        Date::new(y, m, day).unwrap()
    }

    #[test]
    fn calendar_labels_use_the_selected_rustyfiles_language() {
        assert_eq!(calendar_lang(crate::i18n::Lang::System), CalendarLocale::System);
        assert_eq!(calendar_lang(crate::i18n::Lang::Tr), CalendarLocale::Turkish);
        assert_eq!(calendar_lang(crate::i18n::Lang::En), CalendarLocale::English);
        assert_eq!(calendar_lang(crate::i18n::Lang::from_code("ru-RU")), CalendarLocale::Named("ru-RU"));
    }

    #[test]
    fn a_day_is_marked_once_for_each_calendar_that_has_an_event_on_it() {
        let on = |day: u32, feeds: &[usize]| FeedDay {
            feeds: feeds.to_vec(),
            event: rf_core::ical::Occurrence { day: chrono::NaiveDate::from_ymd_opt(2026, 10, day).unwrap(), time: None, summary: String::new(), location: String::new() },
        };
        // issue 3589: a lunar calendar has an event every day, a holiday calendar on a few
        let m = marks(&[on(1, &[1]), on(1, &[0]), on(1, &[1]), on(9, &[1]), on(20, &[0, 2])]);
        assert_eq!(m.get(&d(2026, 10, 1)), Some(&vec![0, 1]), "both calendars, each once, in the setting's order");
        assert_eq!(m.get(&d(2026, 10, 9)), Some(&vec![1]));
        assert_eq!(m.get(&d(2026, 10, 20)), Some(&vec![0, 2]));
        assert_eq!(m.get(&d(2026, 10, 2)), None);
    }

    #[test]
    fn calendars_have_colours_of_their_own_and_the_first_keeps_the_accent() {
        // blue, orange, green, red, purple, grey
        for accent in [0x0A84FF, 0xFF9F0A, 0x30D158, 0xFF453A, 0xBF5AF2, 0x8E8E93] {
            let accent = gpui::Hsla::from(gpui::rgb(accent));
            let shown = feed_colours(&[None; 5], accent);
            assert_eq!(shown[0], accent);
            for (i, a) in shown.iter().enumerate() {
                for b in &shown[i + 1..] {
                    let turn = (a.h - b.h).abs();
                    assert!(turn.min(1.0 - turn) > 0.05 || (a.s - b.s).abs() > 0.3, "{a:?} and {b:?} look alike");
                }
            }
            assert_eq!(feed_colours(&[None; 100], accent).len(), 100, "any number of addresses has a colour");
        }
    }

    #[test]
    fn a_colour_the_user_chose_is_kept_and_not_given_to_another_calendar() {
        let accent = gpui::Hsla::from(gpui::rgb(0x0A84FF));
        let hsla = |c: u32| gpui::Hsla::from(gpui::rgb(c));
        // the second would have been orange, which the third chose
        let shown = feed_colours(&[None, None, Some(0xFF9F0A)], accent);
        assert_eq!((shown[0], shown[2]), (accent, hsla(0xFF9F0A)));
        assert_ne!(shown[1], shown[2]);
        assert_eq!(feed_colours(&[Some(0x123456), Some(0x123456)], accent), [hsla(0x123456), hsla(0x123456)], "the user's own word, the first one's too");
    }

    #[test]
    fn a_long_event_has_the_lines_the_day_leaves_free() {
        assert_eq!(share_lines(&[2, 1, 1], 4), [2, 1, 1], "three events: the free line goes to the long one");
        assert_eq!(share_lines(&[1, 3], 4), [1, 3]);
        assert_eq!(share_lines(&[4, 2], 4), [2, 2], "two long ones share");
        assert_eq!(share_lines(&[9], 4), [4]);
        assert_eq!(share_lines(&[2, 2, 2], 3), [1, 1, 1], "more events than shown: the last line says how many");
        assert_eq!(share_lines(&[1], 4), [1]);
        assert!(share_lines(&[], 4).is_empty());
    }

    #[test]
    fn the_panel_opens_on_today_and_home_and_the_title_come_back_to_it() {
        let mut m = CalModel::new(d(2026, 11, 12));
        assert_eq!(m.chosen, d(2026, 11, 12));
        m.key(Key::PageUp);
        m.key(Key::Left);
        assert_eq!(m.chosen, d(2026, 10, 11));
        m.key(Key::Home);
        assert_eq!(m.chosen, m.today);
        m.step_month(3);
        assert_eq!(m.chosen, d(2027, 2, 12));
        m.go_today();
        assert_eq!(m.chosen, m.today);
    }

    #[test]
    fn the_month_buttons_stop_at_the_ends_of_the_years() {
        let mut m = CalModel::new(d(1900, 1, 15));
        assert!(!m.can_step(-1));
        assert!(m.can_step(1));
        m.step_month(-1);
        assert_eq!(m.chosen, d(1900, 1, 1), "held inside the years");
        let mut m = CalModel::new(d(2100, 12, 15));
        assert!(!m.can_step(1));
        assert!(m.can_step(-1));
        m.step_month(1);
        assert_eq!(m.chosen.year, 2100);
        let m = CalModel::new(d(2026, 6, 15));
        assert!(m.can_step(-1) && m.can_step(1));
    }

    #[test]
    fn a_click_on_a_dimmed_day_moves_to_its_month() {
        let mut m = CalModel::new(d(2026, 11, 12));
        let grid = m.grid(0);
        let first = grid[0][0];
        assert!(!first.in_month, "26 October is in the grid of November");
        m.pick(first.date);
        assert_eq!(m.grid(0)[1][0].date.month, 10, "the grid is October's now");
    }

    #[test]
    fn a_panel_left_open_over_midnight_follows_the_day_only_if_it_was_on_today() {
        let mut m = CalModel::new(d(2026, 11, 12));
        m.new_day(d(2026, 11, 13));
        assert_eq!((m.chosen, m.today), (d(2026, 11, 13), d(2026, 11, 13)));
        let mut m = CalModel::new(d(2026, 11, 12));
        m.key(Key::Right);
        m.key(Key::Right);
        m.new_day(d(2026, 11, 13));
        assert_eq!(m.chosen, d(2026, 11, 14), "the user moved away: left where they put it");
        assert_eq!(m.today, d(2026, 11, 13));
    }

    #[test]
    fn the_seconds_tick_on_the_second() {
        assert_eq!(ms_to_next_second(0), 1000);
        assert_eq!(ms_to_next_second(250), 750);
        assert_eq!(ms_to_next_second(999), 1);
        assert_eq!(ms_to_next_second(5000), 1, "a bad reading still waits");
    }

    #[test]
    fn the_height_does_not_depend_on_the_month() {
        // six rows always: February 2026 (four weeks exactly) and a month that needs six rows are the same height
        assert!(height() > 380.0 && height() < 520.0, "{}", height());
        assert_eq!(CalModel::new(d(2026, 2, 1)).grid(0).len(), 6);
        assert_eq!(CalModel::new(d(2026, 8, 1)).grid(0).len(), 6);
    }
}
