//! The convert ring (the converter's step 1c, Filee-style): the target formats of some files as a ring of slices around the pointer.
//! Opened two ways: a middle click on a file (the selection, when the file is part of it), or a drag that rests over the empty part
//! of the folder the files come from (where a drop would do nothing). A slice chosen (a click, or letting go of the drag on it)
//! converts the files to it; the middle, or anywhere away from the ring, does nothing.
//!
//! The rows are the right-click menu's "Dönüştür" submenu (`ctx_menu::convert_rows`), so the ring and the menu always offer the same
//! things and run the same work. This file is the ring's geometry (the slices, which one the pointer is on) and its look; `FolderView`
//! decides when it opens and what a choice does.
//!
//! THE LOOK (the user's: "a pie with a round hole in the middle, a zap in the middle, an arrow turning around it"): one slice a format,
//! a hair of space between slices, the slice under the pointer in the accent colour and pushed out a little; in the hole a disc with a
//! zap and an arrow that circles it. Opening, the slices are swept in clockwise one after the other while the ring settles to its
//! size. With animations off (Settings > Appearance, or Windows' own switch) it is all there at once and the arrow stands still.
//!
//! HOLDING ON A SLICE (the user's: "stay long on PDF and the others shrink and fade, PDF shows a settings icon; let go like that and
//! the conversion settings come"): after [`HOLD_MS`] on one slice the ring arms that slice's options. Choosing it then runs the row
//! as a Shift+click on the menu row does (`ctx_menu::with_options`): the row's settings dialog, where the row has one.
//!
//! THE NAMES: what a menu row says in brackets stands under the format in smaller letters ("JPEG", "one frame"), and each name is
//! fitted to its own slice (`fit`). On one line they left their slices in every language: the ring's size counts the slices only.

use std::cell::OnceCell;
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rf_ui::{Icon, IconName as L};
use gpui::*;
use rf_ui::FluentBuilder as _;

use crate::fluent_menu::{Item, Run, Sub};
use crate::theme::Palette;

/// How long the pointer rests (during a drag) before the ring opens.
pub const DWELL: Duration = Duration::from_millis(420);
/// How far the pointer may drift while it "rests".
pub const STILL_PX: f32 = 6.0;
/// At most this many slices: more would make them too thin for their names (a picture has about a dozen targets).
pub const MAX_TARGETS: usize = 14;
/// How long without a drag event before a ring opened by a drag closes (Esc ended the drag, or it left the window). Windows repeats
/// the drag-over event while the pointer rests, so a resting pointer keeps it open.
pub const QUIET: Duration = Duration::from_millis(300);

/// The hole's radius: inside it nothing is chosen.
pub const HOLE_R: f32 = 50.0;
/// The disc with the zap, in the middle of the hole, and the circle the arrow runs on.
const DISC_R: f32 = 24.0;
const ARROW_R: f32 = 37.0;
/// The space between two slices, in px along their middle.
const GAP_PX: f32 = 3.0;
/// How far the slice under the pointer stands out.
const LIFT_PX: f32 = 8.0;
/// The opening: each slice's own sweep, and its lag behind the one before it (the slices come one by one).
const SLICE_MS: f32 = 170.0;
const STAGGER_MS: f32 = 42.0;
const OPEN_MS: f32 = 300.0;
/// How long the pointer stays on one slice before its options are armed, and how long the others take to step back.
pub const HOLD_MS: f32 = 700.0;
const ARM_MS: f32 = 200.0;
/// The size of the format on a slice and the height of its line, and the size of the note under it, at the usual text size.
const NAME_PX: f32 = 12.0;
const NAME_LINE: f32 = 14.0;
const NOTE_PX: f32 = 10.0;
/// A note that does not fit is made smaller in these steps, down to this size at any text size, before it is cut.
const NOTE_STEP: f32 = 0.5;
const NOTE_MIN_PX: f32 = 8.5;
const NOTE_LINES: usize = 3;
/// A note's line is this much higher than its letters' size.
const NOTE_LINE: f32 = 1.2;
/// One turn of the arrow.
const TURN_MS: f32 = 1600.0;

/// Whether a ring is open in some list: the other drop targets leave the drop effect to it meanwhile (`show_drop_effect`).
static OPEN: AtomicBool = AtomicBool::new(false);

pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// How a ring was opened, which decides how it is used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// A drag rests: letting go on a slice converts; going far from the ring closes it and the drag goes on.
    Drag,
    /// A middle click: a click (left or middle) on a slice converts, anywhere else closes it.
    Click,
}

/// A list's ring: the resting point being timed during a drag, the dragged files (taken once per drag) and the open ring.
#[derive(Default)]
pub struct RingState {
    pub open: Option<Ring>,
    /// Where the pointer is resting (list coordinates) and the timer's number.
    pub rest: Option<(Point<Pixels>, u64)>,
    pub serial: u64,
    /// The dragged files, and whether they all come from the list's folder.
    pub paths: Option<(Rc<Vec<PathBuf>>, bool)>,
    /// When a drag event last reached the list.
    pub seen: Option<Instant>,
    /// When a drag event last landed on a folder or program drop target inside the list
    /// (where a drop does something, so the convert ring must not open over it — issue 4576).
    pub over_target: Option<Instant>,
}

impl RingState {
    /// Ends the ring (a choice, a drop, or the drag left): what was open, if anything.
    pub fn end(&mut self) -> Option<Ring> {
        self.rest = None;
        self.paths = None;
        self.seen = None;
        self.over_target = None;
        if self.open.is_some() {
            OPEN.store(false, Ordering::Relaxed);
        }
        self.open.take()
    }

    /// Records that the current drag pointer is over a folder or program drop target in this list.
    pub fn note_target(&mut self, now: Instant) {
        self.over_target = Some(now);
    }

    /// Whether the drag pointer is currently over an item drop target (folder/program) in this list,
    /// which should receive the drop or spring-open instead of popping up the convert ring.
    pub fn target_blocks_open(&self, now: Instant) -> bool {
        self.over_target.is_some_and(|t| now.saturating_duration_since(t) <= QUIET)
    }

    /// Escape: puts an open ring away and says so, so the key does nothing else (it must not also clear the selection). With no
    /// ring open it changes nothing and is false. A ring opened by a drag only goes away: the drag is Windows' own and Esc cancels
    /// it there, so no drop comes.
    pub fn escape(&mut self) -> bool {
        self.end().is_some()
    }

    pub fn show(&mut self, ring: Ring) {
        OPEN.store(true, Ordering::Relaxed);
        self.open = Some(ring);
    }
}

/// Whether `a` and `b` are close enough to call the pointer still.
pub fn still(a: Point<Pixels>, b: Point<Pixels>) -> bool {
    let (dx, dy) = (f32::from(a.x - b.x), f32::from(a.y - b.y));
    dx * dx + dy * dy <= STILL_PX * STILL_PX
}

/// One target: its label and the work it starts (the menu row's own).
#[derive(Clone)]
pub struct Target {
    pub label: SharedString,
    pub run: Run,
}

/// An open ring: its centre (in the list's own coordinates), its targets, the one under the pointer.
pub struct Ring {
    pub center: Point<Pixels>,
    pub targets: Vec<Target>,
    pub hot: Option<usize>,
    /// When `hot` last changed (the slice standing out eases in).
    pub hot_since: Instant,
    pub serial: u64,
    pub opened: Instant,
    pub mode: Mode,
    /// The names as they fit their slices, worked out at the first paint (the ring is painted again every frame).
    names: OnceCell<Vec<Name>>,
}

impl Ring {
    pub fn new(center: Point<Pixels>, targets: Vec<Target>, serial: u64, mode: Mode) -> Ring {
        let now = Instant::now();
        Ring { center, targets, hot: None, hot_since: now, serial, opened: now, mode, names: OnceCell::new() }
    }

    /// Puts the pointer at `(dx, dy)` from the centre; true when the slice under it changed. Far away chooses nothing.
    pub fn point_at(&mut self, dx: f32, dy: f32) -> bool {
        let h = hit(dx, dy, self.targets.len()).flatten();
        if h == self.hot {
            return false;
        }
        self.hot = h;
        self.hot_since = Instant::now();
        true
    }

    /// Whether the slice under the pointer has been held long enough for its options (see [`HOLD_MS`]).
    pub fn options_armed(&self) -> bool {
        self.hot.is_some() && self.hot_since.elapsed().as_secs_f32() * 1000.0 >= HOLD_MS
    }
}

/// The menu's rows that can be a target: enabled actions (the hint rows and separators are not).
pub fn targets_of(rows: Vec<Item>) -> Vec<Target> {
    let mut out = Vec::new();
    for row in rows {
        match row {
            Item::Action { label, enabled: true, run, .. } => out.push(Target { label, run }),
            // (a submenu inside the Convert menu: its own rows join the ring)
            Item::Sub { items: Sub::Items(items), .. } => out.extend(targets_of(items.to_vec())),
            _ => {}
        }
    }
    out
}

/// The ring's outer radius for `n` slices: wide enough at its middle for a short name in each slice, between 124 and 170.
pub fn outer_radius(n: usize) -> f32 {
    // the slice's chord at the middle radius must hold about 52 px of name
    let mid = if n <= 2 { 0.0 } else { 26.0 / (PI / n as f32).sin() };
    (2.0 * mid - HOLE_R).clamp(HOLE_R + 74.0, 170.0)
}

/// A name as it stands on its slice: the format, the lines of the note under it and their size, and how far the middle of it all is
/// from the middle of the slice.
#[derive(Clone, Debug, Default, PartialEq)]
struct Name {
    name: String,
    note: Vec<String>,
    note_px: f32,
    shift: (f32, f32),
}

/// A row's label as the format and what it says in brackets: "JPEG (one frame)" is "JPEG" and "one frame". Chinese and Japanese have
/// wide brackets.
fn split_label(label: &str) -> (&str, &str) {
    let label = label.trim();
    if let Some(body) = label.strip_suffix([')', '\u{ff09}'])
        && let Some((name, note)) = body.split_once(['(', '\u{ff08}'])
        && !name.trim().is_empty()
    {
        return (name.trim(), note.trim());
    }
    (label, "")
}

/// The parts a note may be broken between, each with whether a space stands before it: its words, and the letters of Chinese and
/// Japanese, which have no spaces (but not before a mark or a small letter that belongs to the one before it).
fn pieces(note: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for word in note.split_whitespace() {
        let mut first = true;
        for c in word.chars() {
            let own = matches!(c, '\u{3041}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}') && !"ーっッゃゅょャュョァィゥェォンん".contains(c);
            match out.last_mut() {
                Some((_, piece)) if !first && !own => piece.push(c),
                _ => out.push((first, c.to_string())),
            }
            first = false;
        }
    }
    out
}

/// The inside of slice `i` of `n`, around the ring's centre.
struct Slice {
    middle: (f32, f32),
    r_out: f32,
    /// The directions that point into the slice from its two straight edges; a ring of one slice has none.
    edges: Option<[(f32, f32); 2]>,
}

impl Slice {
    fn new(i: usize, n: usize) -> Slice {
        let (a, half, r_out) = (angle(i, n), PI / n.max(1) as f32, outer_radius(n));
        let mid = (HOLE_R + r_out) / 2.0;
        let (from, to) = (a - half, a + half);
        Slice { middle: (a.cos() * mid, a.sin() * mid), r_out, edges: (n > 1).then(|| [(-from.sin(), from.cos()), (to.sin(), -to.cos())]) }
    }

    /// Whether the point is inside, with a little room to the edges.
    fn holds(&self, x: f32, y: f32) -> bool {
        let r = (x * x + y * y).sqrt();
        r >= HOLE_R + 2.0 && r <= self.r_out - 3.0 && self.edges.is_none_or(|e| e.iter().all(|(ex, ey)| x * ex + y * ey >= GAP_PX / 2.0 + 2.0))
    }

    /// The widest line of text around `x` that stays inside between the heights `top` and `bottom`.
    fn width_at(&self, x: f32, top: f32, bottom: f32) -> f32 {
        let holds = |half: f32| [top, (top + bottom) / 2.0, bottom].iter().all(|y| self.holds(x - half, *y) && self.holds(x + half, *y));
        if !holds(0.0) {
            return 0.0;
        }
        let (mut fits, mut too_wide) = (0.0, self.r_out);
        while too_wide - fits > 0.5 {
            let half = (fits + too_wide) / 2.0;
            if holds(half) { fits = half } else { too_wide = half }
        }
        2.0 * fits
    }
}

/// `label` fitted to slice `i` of `n`, at the text size `scale` (1 is the usual). The note is tried in its full size and in as few
/// lines as can be, everywhere near the middle of the slice, then smaller; only what fits nowhere is cut, with "…".
/// `width` measures a text: the format's (true) at `NAME_PX`, a note's (false) at `NOTE_PX`.
fn fit(label: &str, i: usize, n: usize, scale: f32, width: &dyn Fn(&str, bool) -> f32) -> Name {
    let slice = Slice::new(i, n);
    let (name, note) = split_label(label);
    let (name_w, name_h) = (width(name, true) * scale, NAME_LINE * scale);
    let pieces: Vec<(f32, f32, String)> =
        pieces(note).into_iter().map(|(space, s)| (if space { width("n n", false) - width("nn", false) } else { 0.0 }, width(&s, false), s)).collect();
    // the places to try for the middle of the text, the slice's own middle first
    let mut places: Vec<(f32, f32)> = (-6..=6).flat_map(|x| (-6..=6).map(move |y| (x as f32 * 4.0, y as f32 * 4.0))).collect();
    places.sort_by(|a, b| (a.0 * a.0 + a.1 * a.1).total_cmp(&(b.0 * b.0 + b.1 * b.1)));
    // the note in `count` lines around `place`: the lines, and how many pieces are in them. None when the format does not fit there.
    let lay = |place: (f32, f32), px: f32, count: usize| -> Option<(Vec<String>, usize)> {
        let (x, middle) = (slice.middle.0 + place.0, slice.middle.1 + place.1);
        let line_h = px * NOTE_LINE;
        let top = middle - (name_h + line_h * count as f32) / 2.0;
        if slice.width_at(x, top + 2.0 * scale, top + name_h - scale) < name_w {
            return None;
        }
        let (mut lines, mut next) = (Vec::new(), 0);
        for l in 0..count {
            let y = top + name_h + line_h * l as f32;
            let room = slice.width_at(x, y + 1.0, y + line_h - 1.0) * NOTE_PX / px;
            let (mut line, mut used) = (String::new(), 0.0);
            while let Some((space, w, text)) = pieces.get(next) {
                let space = if line.is_empty() { 0.0 } else { *space };
                if used + space + w > room {
                    break;
                }
                if space > 0.0 {
                    line.push(' ');
                }
                line.push_str(text);
                used += space + w;
                next += 1;
            }
            if line.is_empty() {
                break;
            }
            lines.push(line);
        }
        Some((lines, next))
    };
    // (fewer lines than there was room for: they are drawn around their own middle, so it moves up to where they were measured)
    let done = |note: Vec<String>, px: f32, place: (f32, f32), count: usize| {
        let shift = (place.0, place.1 - (count - note.len()) as f32 * px * NOTE_LINE / 2.0);
        Name { name: name.to_string(), note, note_px: px, shift }
    };
    let mut px = NOTE_PX * scale;
    if pieces.is_empty() {
        let shift = places.into_iter().find(|p| lay(*p, px, 0).is_some()).unwrap_or_default();
        return Name { name: name.to_string(), note: Vec::new(), note_px: px, shift };
    }
    let smallest = px.min(NOTE_MIN_PX);
    loop {
        for count in 1..=NOTE_LINES {
            for place in &places {
                if let Some((lines, placed)) = lay(*place, px, count) && placed == pieces.len() {
                    return done(lines, px, *place, count);
                }
            }
        }
        if px <= smallest {
            break;
        }
        px = (px - NOTE_STEP).max(smallest);
    }
    // it fits nowhere: the place that takes the most of it, and the "…" in the last line
    let mut best: Option<(usize, (f32, f32), Vec<String>)> = None;
    for place in &places {
        if let Some((lines, placed)) = lay(*place, px, NOTE_LINES) && best.as_ref().is_none_or(|b| placed > b.0) {
            best = Some((placed, *place, lines));
        }
    }
    let (placed, shift, mut lines) = best.unwrap_or_default();
    // (what comes next goes after the last line, or on a line of its own when there is one left)
    let rest: String = pieces[placed..].iter().enumerate().map(|(k, (space, _, s))| if k > 0 && *space > 0.0 { format!(" {s}") } else { s.clone() }).collect();
    let mut last = if lines.len() < NOTE_LINES { rest } else { format!("{}{}{rest}", lines.pop().unwrap_or_default(), if pieces.get(placed).is_some_and(|p| p.0 > 0.0) { " " } else { "" }) };
    let line_h = px * NOTE_LINE;
    let y = slice.middle.1 + shift.1 - (name_h + line_h * NOTE_LINES as f32) / 2.0 + name_h + line_h * lines.len() as f32;
    let room = slice.width_at(slice.middle.0 + shift.0, y + 1.0, y + line_h - 1.0) * NOTE_PX / px;
    while !last.is_empty() && width(&format!("{}\u{2026}", last.trim_end()), false) > room {
        last.pop();
    }
    if !last.is_empty() {
        lines.push(format!("{}\u{2026}", last.trim_end()));
    }
    done(lines, px, shift, NOTE_LINES)
}

/// Half the side of the square a ring of `n` slices is drawn in: the ring, a held slice standing out, and a little room.
pub fn box_half(n: usize) -> f32 {
    outer_radius(n) + LIFT_PX + 6.0 + 4.0
}

/// Where a ring of `n` slices asked for at `at` is put so that all of it is inside the window (`size`, window coordinates): where it
/// was asked for (the user, 2026-12-10: "open it exactly where I middle-clicked"), moved in only as far as the window's own edge
/// needs, as nothing can be drawn past it. A window smaller than the ring gets it in its middle. (The ring is drawn on the window's
/// top layer, so a part of it over the toolbar takes its clicks too.)
pub fn fit_center(at: Point<Pixels>, size: Size<Pixels>, n: usize) -> Point<Pixels> {
    let m = box_half(n);
    let fit = |v: f32, len: f32| if len < 2.0 * m { len / 2.0 } else { v.clamp(m, len - m) };
    point(px(fit(f32::from(at.x), f32::from(size.width))), px(fit(f32::from(at.y), f32::from(size.height))))
}

/// The angle of the middle of slice `i` of `n` (radians, 0 = right, growing clockwise on the screen), the first at the top.
pub fn angle(i: usize, n: usize) -> f32 {
    -PI / 2.0 + i as f32 * TAU / n.max(1) as f32
}

/// What the pointer at `(dx, dy)` from the centre means: `Some(Some(i))` on slice `i`, `Some(None)` in the hole (nothing chosen),
/// `None` far outside the ring (a drag's ring closes and the drag goes on).
pub fn hit(dx: f32, dy: f32, n: usize) -> Option<Option<usize>> {
    let d = (dx * dx + dy * dy).sqrt();
    if d < HOLE_R || n == 0 {
        return Some(None);
    }
    if d > outer_radius(n) + 48.0 {
        return None;
    }
    let a = dy.atan2(dx);
    let step = TAU / n as f32;
    // the slice whose middle is nearest by angle
    let from_first = (a - angle(0, n)).rem_euclid(TAU);
    Some(Some(((from_first / step).round() as usize) % n))
}

/// The settling curve: a quick rise that overshoots a touch and comes back.
fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.2;
    let c3 = c1 + 1.0;
    let x = t - 1.0;
    1.0 + c3 * x * x * x + c1 * x * x
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// How far slice `i` is in its opening, 0 to 1, `ms` after the ring opened.
fn slice_progress(i: usize, ms: f32) -> f32 {
    ((ms - i as f32 * STAGGER_MS) / SLICE_MS).clamp(0.0, 1.0)
}

/// Points along a circle of radius `r` around `c` from angle `a0` to `a1`.
fn arc(c: (f32, f32), r: f32, a0: f32, a1: f32, out: &mut Vec<Point<Pixels>>) {
    let steps = (((a1 - a0).abs() * r) / 4.0).ceil().max(2.0) as usize;
    for k in 0..=steps {
        let a = a0 + (a1 - a0) * k as f32 / steps as f32;
        out.push(point(px(c.0 + a.cos() * r), px(c.1 + a.sin() * r)));
    }
}

fn fill(points: &[Point<Pixels>]) -> Option<Path> {
    let mut b = PathBuilder::fill();
    b.add_polygon(points, true);
    b.build().ok()
}

fn stroke(points: &[Point<Pixels>], width: f32, closed: bool) -> Option<Path> {
    let mut b = PathBuilder::stroke(px(width));
    b.add_polygon(points, closed);
    b.build().ok()
}

impl Ring {
    /// The ring drawn around `at` (in its parent's coordinates; the parent's own size does not matter). The caller asks for the next frame
    /// while it is open and animations are on: the arrow keeps turning.
    pub fn render(&self, p: &Palette, at: Point<Pixels>, font: &SharedString, window: &Window) -> AnyElement {
        let n = self.targets.len();
        let scale = crate::settings::text_scale();
        let names = self.names.get_or_init(|| {
            let width = |text: &str, name: bool| -> f32 {
                let mut run = window.text_style().to_run(text.len());
                run.font.family = font.clone();
                run.font.weight = if name { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                let size = px(if name { NAME_PX } else { NOTE_PX });
                window.text_system().shape_line(text.to_owned().into(), size, &[run], None).width.into()
            };
            self.targets.iter().enumerate().map(|(i, t)| fit(&t.label, i, n, scale, &width)).collect()
        });
        let outer = outer_radius(n);
        let animate = crate::settings::animations();
        let ms = if animate { self.opened.elapsed().as_secs_f32() * 1000.0 } else { 10_000.0 };
        let hot_ms = if animate { self.hot_since.elapsed().as_secs_f32() * 1000.0 } else { 10_000.0 };
        let (cx_, cy_) = (f32::from(at.x), f32::from(at.y));
        // the whole ring settles from a little smaller as it opens
        let grow = 0.86 + 0.14 * ease_out_back((ms / OPEN_MS).clamp(0.0, 1.0));
        let turn = if animate { (ms / TURN_MS) * TAU } else { 0.0 };
        let hot = self.hot;
        let lift = LIFT_PX * ease_out_cubic(hot_ms / 110.0);
        // the disc in the hole pops up as the ring opens
        let pop = ease_out_back((ms / (OPEN_MS * 0.8)).clamp(0.0, 1.0));
        // held on one slice: the others step back (thinner, fainter) and the held one shows a gear
        let real_hot_ms = self.hot_since.elapsed().as_secs_f32() * 1000.0;
        let arm = if hot.is_none() || real_hot_ms < HOLD_MS {
            0.0
        } else if animate {
            ease_out_cubic((real_hot_ms - HOLD_MS) / ARM_MS)
        } else {
            1.0
        };

        let surface = p.card_bg;
        let line = p.border;
        let accent = p.accent;
        // the hole hides what is under it, a shade darker than the slices: an empty ring, not a window onto the list
        let hole = p.content_bg;
        let shadow = gpui::black().opacity(if p.dark { 0.35 } else { 0.14 });

        let painter = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let o = (f32::from(bounds.origin.x) + cx_, f32::from(bounds.origin.y) + cy_);
                let step = TAU / n.max(1) as f32;
                let open = ease_out_cubic(ms / OPEN_MS);
                if open > 0.0 {
                    let mut pts = Vec::new();
                    arc(o, (HOLE_R - GAP_PX) * grow, 0.0, TAU, &mut pts);
                    if let Some(path) = fill(&pts) {
                        window.paint_path(path, hole.opacity(0.94 * open));
                    }
                }
                for i in 0..n {
                    let t = slice_progress(i, ms);
                    if t <= 0.0 {
                        continue;
                    }
                    let is_hot = hot == Some(i);
                    let r_in = HOLE_R * grow;
                    let r_out = outer * grow + if is_hot { lift + 6.0 * arm } else { -28.0 * arm };
                    let t = if is_hot { t } else { t * (1.0 - 0.72 * arm) };
                    let mid_r = (r_in + r_out) / 2.0;
                    let half_gap = (GAP_PX / 2.0) / mid_r;
                    // the slice is swept clockwise from its start edge
                    let a0 = angle(i, n) - step / 2.0 + half_gap;
                    let full = step - 2.0 * half_gap;
                    let a1 = a0 + full * ease_out_cubic(t);
                    let mut pts = Vec::new();
                    arc(o, r_out, a0, a1, &mut pts);
                    arc(o, r_in, a1, a0, &mut pts);
                    // a soft shadow a few px under the slice
                    let shade: Vec<Point<Pixels>> = pts.iter().map(|q| point(q.x, q.y + px(3.))).collect();
                    if let Some(path) = fill(&shade) {
                        window.paint_path(path, shadow.opacity(shadow.a * t));
                    }
                    let body = if is_hot { accent } else { surface };
                    if let Some(path) = fill(&pts) {
                        window.paint_path(path, body.opacity(t * if is_hot { 1.0 } else { 0.97 }));
                    }
                    if !is_hot && let Some(path) = stroke(&pts, 1.0, true) {
                        window.paint_path(path, line.opacity(t));
                    }
                }
                // the arrow circling the disc: three quarters of a circle and a head at its leading end
                if open > 0.0 {
                    let a0 = turn;
                    let a1 = turn + 1.5 * PI * open;
                    let mut pts = Vec::new();
                    arc(o, ARROW_R, a0, a1, &mut pts);
                    if let Some(path) = stroke(&pts, 2.4, false) {
                        window.paint_path(path, accent.opacity(open));
                    }
                    // the head: a small triangle pointing along the circle, clockwise
                    let tip = (o.0 + a1.cos() * ARROW_R, o.1 + a1.sin() * ARROW_R);
                    let (tx, ty) = (-a1.sin(), a1.cos());
                    let (nx, ny) = (a1.cos(), a1.sin());
                    let head = [
                        point(px(tip.0 + tx * 6.0), px(tip.1 + ty * 6.0)),
                        point(px(tip.0 - tx * 2.0 + nx * 5.0), px(tip.1 - ty * 2.0 + ny * 5.0)),
                        point(px(tip.0 - tx * 2.0 - nx * 5.0), px(tip.1 - ty * 2.0 - ny * 5.0)),
                    ];
                    if let Some(path) = fill(&head) {
                        window.paint_path(path, accent.opacity(open));
                    }
                }
                // the disc in the middle, and a filled zap on it (the icon set's zap is only an outline)
                let r = DISC_R * pop.max(0.0);
                if r > 1.0 {
                    let mut pts = Vec::new();
                    arc(o, r, 0.0, TAU, &mut pts);
                    if let Some(path) = fill(&pts) {
                        window.paint_path(path, surface);
                    }
                    if let Some(path) = stroke(&pts, 1.0, true) {
                        window.paint_path(path, line);
                    }
                    // Lucide's zap on its 24 px grid, as one polygon, drawn 20 px high
                    let s = 20.0 / 24.0 * pop.clamp(0.0, 1.0);
                    let zap: Vec<Point<Pixels>> = [(13.0, 2.0), (3.0, 14.0), (12.0, 14.0), (11.0, 22.0), (21.0, 10.0), (12.0, 10.0)]
                        .iter()
                        .map(|(x, y)| point(px(o.0 + (x - 12.0) * s), px(o.1 + (y - 12.0) * s)))
                        .collect();
                    if let Some(path) = fill(&zap) {
                        window.paint_path(path, accent);
                    }
                }
            },
        )
        .absolute()
        .inset_0();

        // the names, each in the middle of its slice or as near to it as it fits. When a slice is held the other names go away with
        // their slices: they stayed, and lay over the list's own text
        let mut labels = Vec::new();
        for (i, t) in names.iter().enumerate() {
            let k = slice_progress(i, ms);
            if k <= 0.0 {
                continue;
            }
            let is_hot = hot == Some(i);
            let k = if is_hot { k } else { k * (1.0 - arm) };
            let r_in = HOLE_R * grow;
            let r_out = outer * grow + if is_hot { lift + 6.0 * arm } else { -28.0 * arm };
            let mid = (r_in + r_out) / 2.0;
            let a = angle(i, n);
            let (x, y) = (cx_ + a.cos() * mid + t.shift.0, cy_ + a.sin() * mid + t.shift.1);
            labels.push(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(0.))
                    .h(px(0.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(ease_out_cubic(k))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .whitespace_nowrap()
                            .text_size(px(NAME_PX * scale))
                            .line_height(px(NAME_LINE * scale))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if is_hot { p.accent_text } else { p.text })
                            .child(t.name.clone())
                            .children(t.note.iter().map(|line| {
                                div()
                                    .text_size(px(t.note_px))
                                    .line_height(px(t.note_px * NOTE_LINE))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(if is_hot { p.accent_text } else { p.text_secondary })
                                    .child(line.clone())
                            }))
                            .when(is_hot && arm > 0.0, |d| {
                                d.child(div().opacity(arm).mt(px(2. * arm)).child(Icon::new(L::Settings).size(px(13.)).text_color(p.accent_text)))
                            }),
                    ),
            );
        }

        div().absolute().inset_0().child(painter).children(labels).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{HOLE_R, Name, NOTE_LINE, NOTE_MIN_PX, NOTE_PX, NAME_LINE, Slice, ease_out_back, fit, fit_center, hit, outer_radius, slice_progress, split_label};

    #[test]
    fn the_first_slice_is_at_the_top_and_the_pointer_picks_the_nearest() {
        let n = 6;
        let r = (HOLE_R + outer_radius(n)) / 2.0;
        assert_eq!(hit(0.0, -r, n), Some(Some(0)));
        // to the right (a quarter of the way round): 1.5 of 6 rounds to 2
        assert_eq!(hit(r, 0.0, n), Some(Some(2)));
        assert_eq!(hit(0.0, r, n), Some(Some(3)));
        // a little left of the top is still slice 0, not slice 5
        assert_eq!(hit(-10.0, -r, n), Some(Some(0)));
    }

    #[test]
    fn the_hole_chooses_nothing_and_far_away_leaves_the_ring() {
        assert_eq!(hit(5.0, 5.0, 4), Some(None));
        assert_eq!(hit(0.0, -(HOLE_R - 1.0), 4), Some(None));
        assert_eq!(hit(0.0, -(outer_radius(4) + 200.0), 4), None);
        assert_eq!(hit(80.0, 80.0, 0), Some(None), "no targets, nothing to pick");
    }

    #[test]
    fn more_slices_make_a_wider_ring_within_limits() {
        assert!(outer_radius(3) >= HOLE_R + 74.0);
        assert!(outer_radius(12) > outer_radius(6));
        assert_eq!(outer_radius(40), 170.0);
    }

    /// Letters as wide as Segoe UI's on average, so the test needs no fonts.
    fn width(text: &str, name: bool) -> f32 {
        text.chars().map(|c| if c > '\u{2e80}' { 1.0 } else if name { 0.6 } else { 0.5 }).sum::<f32>() * if name { 12.0 } else { 10.0 }
    }

    fn stays_inside(name: &Name, i: usize, n: usize, scale: f32) -> bool {
        let slice = Slice::new(i, n);
        let (x, line_h) = (slice.middle.0 + name.shift.0, name.note_px * NOTE_LINE);
        let top = slice.middle.1 + name.shift.1 - (NAME_LINE * scale + line_h * name.note.len() as f32) / 2.0;
        let below = top + NAME_LINE * scale;
        slice.width_at(x, top + 2.0 * scale, below - scale) >= width(&name.name, true) * scale
            && name.note.iter().enumerate().all(|(l, text)| {
                let y = below + line_h * l as f32;
                slice.width_at(x, y + 1.0, y + line_h - 1.0) + 0.1 >= width(text, false) * name.note_px / NOTE_PX
            })
    }

    #[test]
    fn a_label_is_a_format_and_a_note() {
        assert_eq!(split_label("JPEG (one frame)"), ("JPEG", "one frame"));
        assert_eq!(split_label("PDF\u{ff08}每张图片一个文件\u{ff09}"), ("PDF", "每张图片一个文件"));
        assert_eq!(split_label("JPEG XL"), ("JPEG XL", ""));
        assert_eq!(split_label("(odd)"), ("(odd)", ""), "a slice always has a name");
    }

    #[test]
    fn every_name_stays_inside_its_slice() {
        let video = ["MP4 (H.264)", "MP4 (HEVC)", "MP4 (AV1)", "M4A (AAC)", "MP3", "WAV", "GIF (animation)", "PNG (ein Einzelbild)", "JPEG (ein Einzelbild)"];
        let pictures =
            ["JPEG", "WebP", "AVIF", "JPEG XL", "TIFF", "BMP", "GIF", "ICO", "QOI", "PNG…", "PDF (один файл)", "PDF (osobny plik dla każdego obrazu)"];
        for labels in [&video[..], &pictures[..], &["PNG (a file for each page)", "JPEG (a file for each page)"][..], &["PDF"][..]] {
            for scale in [0.75, 1.0, 1.25] {
                for (i, label) in labels.iter().enumerate() {
                    let name = fit(label, i, labels.len(), scale, &width);
                    assert!(stays_inside(&name, i, labels.len(), scale), "{label} at {scale}: {name:?}");
                }
            }
        }
    }

    #[test]
    fn a_note_grows_with_the_text_and_shrinks_only_to_fit() {
        for scale in [0.75, 1.0, 1.25] {
            assert_eq!(fit("PNG (one frame)", 7, 9, scale, &width).note_px, NOTE_PX * scale);
        }
        let tight = fit("PDF (osobny plik dla każdego obrazu)", 11, 12, 1.0, &width);
        assert!(tight.note_px >= NOTE_MIN_PX && tight.note.concat().ends_with("obrazu"), "whole: {tight:?}");
        let long = fit("PDF (a separate file for every single one of the pictures)", 11, 12, 1.0, &width);
        assert!(long.note.concat().ends_with('…') && long.note.len() <= 3, "cut: {long:?}");
    }

    #[test]
    fn a_ring_stays_where_it_was_asked_for_unless_the_window_edge_cuts_it() {
        use gpui::{point, px, size};
        let list = size(px(800.), px(600.));
        let m = outer_radius(12) + 18.0;
        // near the top-left corner of the window: pushed in only as far as the window's edge needs
        let c = fit_center(point(px(30.), px(20.)), list, 12);
        assert_eq!((f32::from(c.x), f32::from(c.y)), (m, m));
        // in the middle: left where it was
        let c = fit_center(point(px(400.), px(300.)), list, 12);
        assert_eq!((f32::from(c.x), f32::from(c.y)), (400., 300.));
        // a list too small for the ring: its middle
        let c = fit_center(point(px(10.), px(10.)), size(px(200.), px(150.)), 12);
        assert_eq!((f32::from(c.x), f32::from(c.y)), (100., 75.));
    }

    #[test]
    fn escape_puts_an_open_ring_away_and_is_false_when_none_is_open() {
        use super::{Mode, Ring, RingState, is_open};
        use gpui::{point, px};
        let mut st = RingState::default();
        assert!(!st.escape(), "no ring: Esc is the list's own");
        for mode in [Mode::Click, Mode::Drag] {
            st.show(Ring::new(point(px(10.), px(10.)), Vec::new(), 1, mode));
            assert!(is_open());
            assert!(st.escape());
            assert!(st.open.is_none() && !is_open());
            assert!(!st.escape(), "the second Esc is the list's");
        }
    }

    #[test]
    fn the_opening_sweeps_slice_after_slice_and_settles() {
        assert_eq!(slice_progress(0, 0.0), 0.0);
        assert!(slice_progress(0, 100.0) > slice_progress(5, 100.0));
        assert_eq!(slice_progress(13, 1000.0), 1.0);
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-5);
        assert!(ease_out_back(0.0).abs() < 1e-5);
    }

    /// Issue 4576: resting a drag over a subfolder or program drop target must not pop up the
    /// convert ring; once the pointer leaves the target and rests on empty space for `DWELL`,
    /// the ring is allowed again.
    #[test]
    fn hovering_an_item_drop_target_blocks_the_drag_ring_until_it_leaves() {
        use super::{DWELL, QUIET, RingState};
        use std::time::{Duration, Instant};

        let t0 = Instant::now();
        let mut st = RingState::default();
        assert!(!st.target_blocks_open(t0));

        st.note_target(t0);
        assert!(st.target_blocks_open(t0));
        assert!(st.target_blocks_open(t0 + QUIET));
        assert!(!st.target_blocks_open(t0 + QUIET + Duration::from_millis(1)));
        assert!(!st.target_blocks_open(t0 + DWELL), "DWELL exceeds QUIET so resting on empty space opens on time");

        st.note_target(t0 + Duration::from_millis(100));
        assert!(st.target_blocks_open(t0 + Duration::from_millis(200)));
        st.end();
        assert!(!st.target_blocks_open(t0 + Duration::from_millis(200)));
    }
}
