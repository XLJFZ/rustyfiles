//! Where the three islands go. Pure arithmetic: a work area (device px) and a scale in, three rectangles out.
//!
//! All the design numbers are logical px and are scaled by the monitor's DPI only here, with one rounding rule (round half up per
//! number, never per sum), so the same inputs give the same rectangles on every machine and a test can pin them.
//!
//! THE `scale` OF EVERY FUNCTION HERE IS THE DOCK UNIT: device px per design number, which is the monitor's DPI scale times the dock's
//! size factor (`size::unit`). At the default size the factor is 1.0 and the unit is the DPI scale itself, so the numbers below are
//! the dock the way it always was; the size setting multiplies every length of the dock by passing a different unit, nothing else.

pub use rf_shellguard::tbwork::DockEdge;

/// A rectangle in device px, `right` and `bottom` exclusive (the same shape as Win32's `RECT`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    pub const fn from_xywh(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { left: x, top: y, right: x + w, bottom: y + h }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// Whether `self` covers every pixel of `other` (an empty `other` is covered by anything that is not itself inverted).
    pub const fn covers(&self, other: &Rect) -> bool {
        self.left <= other.left && self.top <= other.top && self.right >= other.right && self.bottom >= other.bottom
    }

    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Convert between screen coordinates and the dock's along-edge/inward axes.
/// The right edge's along-edge coordinate is screen Y; the left edge's is screen Y taken from the top, its inward coordinate the
/// negated screen X; the top edge's axes are the screen's, flipped in Y. In the logical frame the dock's edge is always the
/// BOTTOM (`bottom`) and the edge starts at `left`, which is the frame every layout function here computes in.
/// This conversion is its own inverse EXCEPT on the left edge, where [`edge_axes_back`] is the matching way back (the transpose
/// there negates, and negating twice turns the rectangle inside out); the other three edges invert themselves, and the back
/// conversion says so by existing separately.
pub fn edge_axes(rect: Rect, edge: DockEdge) -> Rect {
    match edge {
        DockEdge::Bottom => rect,
        DockEdge::Right => Rect::new(rect.top, rect.left, rect.bottom, rect.right),
        DockEdge::Top => Rect::new(rect.left, -rect.bottom, rect.right, -rect.top),
        DockEdge::Left => Rect::new(rect.top, -rect.right, rect.bottom, -rect.left),
    }
}

/// The way back from the dock's logical axes to screen coordinates, the inverse of [`edge_axes`]: identical to it on the
/// bottom, right and top edges, and the matching transpose-negate on the left. A caller that converted a rectangle INTO the
/// logical frame converts it back with this one, never with [`edge_axes`] again (on the left edge that would mirror it).
pub fn edge_axes_back(rect: Rect, edge: DockEdge) -> Rect {
    match edge {
        DockEdge::Bottom => rect,
        DockEdge::Right => Rect::new(rect.top, rect.left, rect.bottom, rect.right),
        DockEdge::Top => Rect::new(rect.left, -rect.bottom, rect.right, -rect.top),
        DockEdge::Left => Rect::new(-rect.bottom, rect.left, -rect.top, rect.right),
    }
}

/// Distance of every island's bottom edge from the bottom of the work area, logical px. The same room is kept above the middle island
/// (`RESERVED_HEIGHT`), so this is both gaps a maximized window's user sees: under the dock and between the dock and the window.
/// (10, then 6, until a user asked twice for less room above and below the dock.)
pub const MARGIN_BOTTOM: f32 = 4.0;
static EDGE_GAP_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x4080_0000); // 4.0
/// The chosen distance of the islands from the edge the dock stands at, logical px (issue 4359): `MARGIN_BOTTOM` unless chosen.
/// At 0 the glass stands flush with the screen edge, so a pointer thrown to the very edge lands on the dock.
pub fn margin_bottom() -> f32 { f32::from_bits(EDGE_GAP_BITS.load(std::sync::atomic::Ordering::Relaxed)) }
/// Sets that distance (logical px, 0 to 16).
pub fn set_edge_gap(g: f32) { EDGE_GAP_BITS.store(g.clamp(0.0, 16.0).to_bits(), std::sync::atomic::Ordering::Relaxed); }
/// Distance of the left and the right island from the work area's left and right edge, logical px.
pub const MARGIN_SIDE: f32 = 12.0;
/// The least gap kept between two neighbouring islands, logical px (the middle island gives way when the screen is too narrow).
pub const MIN_GAP: f32 = 8.0;
/// The middle island (the dock).
pub const MIDDLE_HEIGHT: f32 = 72.0;
/// The left and the right island.
pub const SIDE_HEIGHT: f32 = 48.0;
/// Corner radius of every island (a capsule for the 48 px ones).
/// The islands' corner radius in logical px when nothing else is chosen.
pub const DEFAULT_RADIUS: f32 = 24.0;

static RADIUS_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x41C0_0000); // 24.0

/// The islands' corner radius in logical px: Settings > Dock > Corner roundness (issue 463), 24 unless chosen.
pub fn radius() -> f32 {
    f32::from_bits(RADIUS_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Sets the islands' corner radius (logical px, 0 to 32).
pub fn set_radius(r: f32) {
    RADIUS_BITS.store(r.clamp(0.0, 32.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// The corner radius of the panels the dock opens when nothing else is chosen: what Windows gives a large panel. Logical px.
pub const PANEL_RADIUS: f32 = 8.0;
/// The most Settings > Dock > "Corner roundness of the panels" can choose, logical px: rounder, the corner would cut into what the
/// panels draw 12 px from their edges.
pub const PANEL_RADIUS_MAX: f32 = 24.0;

static PANEL_RADIUS_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x4100_0000); // 8.0

/// The corner radius of the panels the dock opens, logical px: [`PANEL_RADIUS`] unless chosen.
pub fn panel_radius() -> f32 {
    f32::from_bits(PANEL_RADIUS_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Sets the panels' corner radius (logical px, 0 to [`PANEL_RADIUS_MAX`]).
pub fn set_panel_radius(r: f32) {
    PANEL_RADIUS_BITS.store(r.clamp(0.0, PANEL_RADIUS_MAX).to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// What `dock_search_radius` is while the search field goes with the panels.
pub const FIELD_LIKE_PANELS: u8 = 255;

static FIELD_RADIUS_BITS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(FIELD_LIKE_PANELS);

/// The corner radius of the dock's search field when it is `height` logical px high.
pub fn field_radius(height: f32) -> f32 {
    field_radius_of(height, FIELD_RADIUS_BITS.load(std::sync::atomic::Ordering::Relaxed), panel_radius())
}

/// [`field_radius`] for a choice and the panels' radius. Going with the panels it is fully round from Windows' own corners on, and less
/// round in the same proportion below them: square panels have a square field.
fn field_radius_of(height: f32, chosen: u8, panel: f32) -> f32 {
    let full = height / 2.0;
    if chosen == FIELD_LIKE_PANELS { full * (panel / PANEL_RADIUS).min(1.0) } else { full.min(chosen as f32) }
}

/// Sets the search field's corner radius (logical px, or [`FIELD_LIKE_PANELS`]).
pub fn set_field_radius(r: u8) {
    FIELD_RADIUS_BITS.store(r, std::sync::atomic::Ordering::Relaxed);
}

/// An icon at rest, the padding inside the middle island and the gap between two items of it, logical px.
pub const ICON_REST: f32 = 44.0;
pub const DOCK_PADDING: f32 = 12.0;
/// The gap between two items of the middle island when nothing else is chosen (see [`icon_gap`]).
pub const ICON_GAP: f32 = 10.0;
/// The least and the most gap Settings > Dock > "Space between icons" can choose, logical px.
pub const ICON_GAP_RANGE: (f32, f32) = (2.0, 32.0);

static ICON_GAP_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x4120_0000); // 10.0

/// The gap between two items of the middle island in logical px: Settings > Dock > "Space between icons" (issue 3197), [`ICON_GAP`]
/// unless chosen. The island's width, the hit test along it and the room the grown icons take all read it, so they agree.
pub fn icon_gap() -> f32 {
    f32::from_bits(ICON_GAP_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Sets the gap between the middle island's items (logical px, kept inside [`ICON_GAP_RANGE`]).
pub fn set_icon_gap(g: f32) {
    ICON_GAP_BITS.store(g.clamp(ICON_GAP_RANGE.0, ICON_GAP_RANGE.1).to_bits(), std::sync::atomic::Ordering::Relaxed);
}
/// Width of the thin separator in the middle island.
pub const SEPARATOR_WIDTH: f32 = 1.0;
/// What the application desktop toolbar reserves above the bottom of the work area: the middle island's height and a margin above
/// it as big as the one below it, so a maximised window does not touch the dock. Logical px.
pub fn reserved_height() -> f32 { MIDDLE_HEIGHT + 2.0 * margin_bottom() }

/// Room kept around every island's glass inside its window, logical px: the glass's anti aliased edge and the pixel the window region
/// keeps beyond it must lie inside the window, and nothing more. This is all a window has by default, because of what the region does
/// (see `hit`): the system shows nothing of a window outside its region, so room for a shadow would be paid for and never seen.
pub const EDGE_MARGIN: f32 = 4.0;
/// The middle island's room above its glass: an icon grown 1.55 times and standing 12 px above the island's bottom reaches 8 px over
/// the glass's top edge, and the region keeps a pixel beyond the icon.
pub const HEADROOM: f32 = 12.0;
/// The middle island's WINDOW room above its glass, which is more than [`HEADROOM`] (what counts as near the dock or on it stays that):
/// the biggest grown icon stands a line (13 px) higher when the names are shown under the icons, reaching 21.2 px over the glass, and
/// a start bounces it 10 px more. With only `HEADROOM` the bounce of a hovered icon hit the window's top edge and was cut there
/// (issue 190), and a grown icon with names did not fit at all. 21.2 + 10, the region's pixel and a little over.
pub const WINDOW_HEADROOM: f32 = 34.0;

/// The middle island's window room above its glass, logical px, with or without the shadow's margin.
pub fn window_headroom(shadow: bool) -> f32 {
    if shadow { SHADOW_MARGIN.max(WINDOW_HEADROOM) } else { WINDOW_HEADROOM }
}
/// Room around every glass when the dock's shadow is switched on (`shadow_on`): the shadow falls 4 px down and up to 22 px out, and a
/// little over. It also holds the middle island's headroom.
pub const SHADOW_MARGIN: f32 = 28.0;
/// What the middle island's window keeps beyond its side margin on each side, for the glass widening while icons grow, logical px.
/// `magnify::the_widest_the_glass_ever_gets_fits_the_reserve` keeps it honest.
pub const MIDDLE_RESERVE: f32 = 40.0;
/// The space between Start and the apps when the two stand side by side (centred together, or the apps on the left; issue 3158),
/// logical px, unless the user chose another (issue 971): the
/// least gap and the middle island's whole reserve, so the glass widens on that side as much as on the other.
pub const LEFT_CENTRE_SPACE: f32 = MIN_GAP + MIDDLE_RESERVE;

/// Whether the dock draws its soft shadow (`RUSTYFILES_DOCK_SHADOW=1`; off otherwise). WHY AN EXPERIMENT AND NOT A SETTING: the
/// islands' windows have a window region so that the pointer passes through what is not the island's, and Windows' documentation
/// says the region is where the system permits drawing; the shadow lies outside the region by design (a shadow that took clicks
/// would be a dead band over the taskbar and over the windows above the dock). So the shadow is expected to be clipped away, and this
/// switch lets the first live run see whether it is. It decides the windows' margins (`placements`) and the glass's shadow.
pub fn shadow_on() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("RUSTYFILES_DOCK_SHADOW").is_ok_and(|v| v == "1"))
}

/// Logical px to device px.
pub fn px(logical: f32, scale: f32) -> i32 {
    (logical * scale).round() as i32
}

/// The logical widths of the three islands' contents (what the app measured or computed): see [`middle_width`] for the middle one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widths {
    pub left: f32,
    pub middle: f32,
    pub right: f32,
}

/// The three islands' rectangles, device px, screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Islands {
    pub left: Rect,
    pub middle: Rect,
    pub right: Rect,
}

/// The rectangles for a work area. All three bottoms are `MARGIN_BOTTOM` above the work area's bottom; the left island sits
/// `MARGIN_SIDE` from the work area's left edge, the right one the same from the right edge, the middle one is centred on the work
/// area. When the three do not fit (a narrow screen, a long search field) the middle one is squeezed (its width shrinks and it is
/// shifted off the centre as far as needed) so that `MIN_GAP` stays between neighbours; the side ones are never squeezed. The
/// middle island's width is never negative.
pub fn islands(work: Rect, scale: f32, widths: Widths) -> Islands {
    islands_with(work, scale, widths, SIDE_HEIGHT)
}

/// The side islands' height for the setting "Yan adalar Dock kadar y�ksek olsun" (`side_tall`): the middle island's, or their own.
/// It is the height of their glass AT REST with the dock at its full height; while the dock is thin a tall side island is as low as
/// the middle one (`thin::glass_height_px`, the app lowers the glass inside the window that this height made).
pub fn side_height(tall: bool) -> f32 {
    if tall { MIDDLE_HEIGHT } else { SIDE_HEIGHT }
}

/// [`islands`] with side islands `side_height` units high (see [`side_height`]). Nothing else moves: the bottoms stay on one line, the
/// widths and the gaps are the same, so a taller side island only reaches higher.
pub fn islands_with(work: Rect, scale: f32, widths: Widths, side_height: f32) -> Islands {
    let bottom = work.bottom - px(margin_bottom(), scale);
    let (lw, mw, rw) = (px(widths.left, scale).max(0), px(widths.middle, scale).max(0), px(widths.right, scale).max(0));
    let (sh, mh) = (px(side_height, scale), px(MIDDLE_HEIGHT, scale));
    let side = px(MARGIN_SIDE, scale);
    let gap = px(MIN_GAP, scale);

    let left = Rect::from_xywh(work.left + side, bottom - sh, lw, sh);
    let right = Rect::from_xywh(work.right - side - rw, bottom - sh, rw, sh);

    let room_l = left.right + gap;
    let room_r = right.left - gap;
    let room = (room_r - room_l).max(0);
    let w = mw.min(room);
    let centred = work.left + (work.width() - w) / 2;
    let x = centred.clamp(room_l, (room_r - w).max(room_l));
    let middle = Rect::from_xywh(x, bottom - mh, w, mh);
    Islands { left, middle, right }
}

fn islands_sized_cross(work: Rect, scale: f32, side_scale: f32, widths: Widths, side_tall: bool, side_base: f32, apps_left: bool, left_centred: Option<f32>, merge_left: bool) -> Islands {
    let bottom = work.bottom - px(margin_bottom(), scale);
    let (lw, mw, rw) = (px(widths.left, side_scale).max(0), px(widths.middle, scale).max(0), px(widths.right, side_scale).max(0));
    let mh = px(MIDDLE_HEIGHT, scale);
    let own_sh = px(side_base, side_scale);
    let sh = if side_tall { own_sh.max(mh) } else { own_sh };
    let side = px(MARGIN_SIDE, scale);
    let gap = px(MIN_GAP, scale);

    // In the two-island layout the leading row uses the app island's scale and needs no separate gap (issue 1939).
    let left = Rect::from_xywh(work.left + side, bottom - sh, if merge_left { 0 } else { lw }, if merge_left { 0 } else { sh });
    let right = Rect::from_xywh(work.right - side - rw, bottom - sh, rw, sh);

    let room_l = left.right + if merge_left { 0 } else { gap };
    let room_r = right.left - gap;
    let room = (room_r - room_l).max(0);
    let wanted = mw + if merge_left { px(widths.left, scale).max(0) } else { 0 };
    let w = wanted.min(room);
    let centred = work.left + (work.width() - w) / 2;
    // The apps beside Start and search, as Windows 10 had them (issue 2004). Not right against the left island: the glass widens on
    // both sides while the icons grow under the pointer (`growth_room` takes the smaller side), so it keeps the room its window
    // reserves for that, as far as the screen allows; a centred island has it on both sides anyway.
    // The space between the left island and the apps is the one the user chose, in both layouts that put the two side by side (issue
    // 3158: with the apps on the left it was always the default, and the setting did nothing). From the least gap up it is that gap
    // and the rest, as before; below it the two come as close as the number says: 0 is glass against glass, and less than 0 lets the
    // glass overlap, which the app asks for in the One bar, where both parts have a padding of their own at that seam.
    let (seam, wide) = match left_centred {
        // (the shared island has nothing before it, and widens at its other end only)
        _ if merge_left => (0, 0),
        Some(space) if space < MIN_GAP => (px(space, scale), 0),
        Some(space) => (gap, px(space - MIN_GAP, scale)),
        None => (gap, px(MIDDLE_RESERVE, scale)),
    };
    let x = if apps_left { left.right + seam + wide.min((room_r - w - room_l).max(0)) } else { centred.clamp(room_l, (room_r - w).max(room_l)) };
    // Start and search right before the apps, the two centred together as one group, as Windows 11 has them (issue 971), with the
    // space between them that the user chose. The default (`LEFT_CENTRE_SPACE`) keeps the room the
    // glass widens into while the icons grow (as the apps on the left do); a smaller space leaves the icons less of it, because
    // `growth_room` takes the smaller side. As far as the screen allows: on a screen too narrow to centre the group the left island
    // stays at its usual margin and the apps give way as they always do.
    let (left, x) = if left_centred.is_some() && !apps_left {
        let extra = wide.min((room_r - room_l - w).max(0));
        let group = lw + seam + extra + w;
        let start = (work.left + (work.width() - group) / 2).clamp(left.left, (room_r - group).max(left.left));
        (Rect::from_xywh(start, left.top, lw, sh), start + lw + seam + extra)
    } else {
        (left, x)
    };
    let middle = Rect::from_xywh(x, bottom - mh, w, mh);
    Islands { left, middle, right }
}

/// [`islands_with`] with an independent dock unit `side_scale` for the left and right islands.
///
/// The middle island, baseline, outer side margins and neighbour gaps keep `scale`; the left and right islands scale their widths
/// and heights by `side_scale`. When `side_tall` is true, side islands are at least as tall as the middle island
/// (`px(MIDDLE_HEIGHT, scale)`) while never shrinking below their own scaled height (`px(SIDE_HEIGHT, side_scale)`). When
/// `side_scale == scale`, this matches [`islands_with`] pixel for pixel.
pub fn islands_sized(work: Rect, scale: f32, side_scale: f32, widths: Widths, side_tall: bool) -> Islands {
    islands_sized_cross(work, scale, side_scale, widths, side_tall, SIDE_HEIGHT, false, None, false)
}

/// Place the three islands along an edge. Widths are lengths along that edge.
pub fn islands_on_edge(work: Rect, scale: f32, widths: Widths, side_height: f32, edge: DockEdge) -> Islands {
    let layout = islands_with(edge_axes(work, edge), scale, widths, side_height);
    Islands {
        left: edge_axes_back(layout.left, edge),
        middle: edge_axes_back(layout.middle, edge),
        right: edge_axes_back(layout.right, edge),
    }
}

/// A box `[x, y, w, h]` of an island drawn as on the bottom edge (y grows towards the dock's edge), in the island's window of
/// `size` as it stands on `edge`. Any one unit for both.
pub fn view_box([x, y, w, h]: [f32; 4], size: (f32, f32), edge: DockEdge) -> [f32; 4] {
    match edge {
        DockEdge::Bottom => [x, y, w, h],
        DockEdge::Top => [x, size.1 - y - h, w, h],
        DockEdge::Right => [y, x, h, w],
        DockEdge::Left => [size.0 - y - h, x, h, w],
    }
}

/// The way back for a point of the window: where it is in the island drawn as on the bottom edge ([`view_box`]).
pub fn view_point((x, y): (f32, f32), size: (f32, f32), edge: DockEdge) -> (f32, f32) {
    match edge {
        DockEdge::Bottom => (x, y),
        DockEdge::Top => (x, size.1 - y),
        DockEdge::Right => (y, x),
        DockEdge::Left => (y, size.0 - x),
    }
}

/// A window's margins `[left, top, right, bottom]` as those of the island drawn as on the bottom edge ([`view_box`]).
pub fn view_margins([left, top, right, bottom]: [f32; 4], edge: DockEdge) -> [f32; 4] {
    match edge {
        DockEdge::Bottom => [left, top, right, bottom],
        DockEdge::Top => [left, bottom, right, top],
        DockEdge::Right => [top, left, bottom, right],
        DockEdge::Left => [top, right, bottom, left],
    }
}

/// Place the three islands along an edge with an independent dock unit `side_scale` for the side islands.
/// On a vertical edge (`Left` or `Right`) with `side_tall`, side islands keep their own scaled column width (`px(MIDDLE_HEIGHT, side_scale)`) so
/// vertical content like the clock never gets squeezed into a narrow `SIDE_HEIGHT` column when `side_scale > scale`.
/// `apps_left`: the middle island stands right beside the left one instead of in the middle of the edge (the bottom and top edges only; issue 2004).
/// `left_centred`: the left island stands this many design units before the middle one and the two are centred together (the bottom
/// and top edges only; issue 971). With `apps_left` it is only the space between the two, which then stand at the left edge (issue 3158).
/// `None`: the left island at the edge, and the usual space.
pub fn islands_sized_on_edge(work: Rect, scale: f32, side_scale: f32, widths: Widths, side_tall: bool, edge: DockEdge, apps_left: bool, left_centred: Option<f32>) -> Islands {
    sized_on_edge(work, scale, side_scale, widths, side_tall, edge, apps_left, left_centred, false)
}

/// Place the shared leading/app island and the separate right island. The zero-sized left rectangle is not a placement;
/// it only marks the leading limit in edge coordinates. Both leading and app widths use `scale`.
pub fn two_islands_on_edge(work: Rect, scale: f32, side_scale: f32, widths: Widths, side_tall: bool, edge: DockEdge, apps_left: bool) -> Islands {
    sized_on_edge(work, scale, side_scale, widths, side_tall, edge, apps_left, None, true)
}

fn sized_on_edge(work: Rect, scale: f32, side_scale: f32, widths: Widths, side_tall: bool, edge: DockEdge, apps_left: bool, left_centred: Option<f32>, merge_left: bool) -> Islands {
    let side_base = if edge.is_vertical() && side_tall { MIDDLE_HEIGHT } else { SIDE_HEIGHT };
    // A vertical dock's side columns are as wide as their OWN size makes them, not at least the middle island: smaller side islands
    // kept the dock's width and only their text got smaller (cheyckit on Discord, 2026-12-13).
    let at_least_middle = side_tall && !edge.is_vertical();
    let flat = !edge.is_vertical();
    let layout = islands_sized_cross(edge_axes(work, edge), scale, side_scale, widths, at_least_middle, side_base, apps_left && flat, left_centred.filter(|_| flat), merge_left);
    Islands {
        left: edge_axes_back(layout.left, edge),
        middle: edge_axes_back(layout.middle, edge),
        right: edge_axes_back(layout.right, edge),
    }
}

/// The three islands joined into one Dock ("Tek ada", issues 1864 and 3385): the side islands move toward the middle until they
/// touch it, keeping their own width and height; the middle does not move. Along an edge, so a right-edge dock's islands join one
/// under the other. Nothing else is imposed: the room between them was the middle's to widen into, so [`growth_room`] becomes 0
/// and the magnified icons make room among themselves instead.
pub fn joined(islands: Islands, edge: DockEdge) -> Islands {
    let left = edge_axes(islands.left, edge);
    let middle = edge_axes(islands.middle, edge);
    let right = edge_axes(islands.right, edge);
    Islands {
        left: edge_axes_back(Rect { left: middle.left - left.width(), right: middle.left, ..left }, edge),
        middle: islands.middle,
        right: edge_axes_back(Rect { left: middle.right, right: middle.right + right.width(), ..right }, edge),
    }
}

/// Like [`joined`], then centres the combined `[left, middle, right]` pill along `area` (clamped inside the outer margins).
pub fn joined_centred(islands: Islands, area: Rect, scale: f32, edge: DockEdge) -> Islands {
    let j = joined(islands, edge);
    let a = edge_axes(area, edge);
    let l = edge_axes(j.left, edge);
    let m = edge_axes(j.middle, edge);
    let r = edge_axes(j.right, edge);
    let total = l.width() + m.width() + r.width();
    let side = px(MARGIN_SIDE, scale);
    let min_x = a.left + side;
    let max_x = (a.right - side - total).max(min_x);
    let start = (a.left + (a.width() - total) / 2).clamp(min_x, max_x);
    let dx = start - (m.left - l.width());
    let shift = |rect: Rect| {
        if rect.width() == 0 && rect.height() == 0 {
            rect
        } else {
            Rect { left: rect.left + dx, right: rect.right + dx, ..rect }
        }
    };
    Islands {
        left: edge_axes_back(shift(l), edge),
        middle: edge_axes_back(shift(m), edge),
        right: edge_axes_back(shift(r), edge),
    }
}

/// An island's window and the glass inside it, device px, screen coordinates. The window is bigger than the glass: the margin holds the
/// shadow and, for the middle island, what grows out of the glass and the room for it to widen. The margin is transparent and lets
/// the pointer through (see `hit`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub window: Rect,
    /// The glass at rest: exactly the rectangle `islands` gave.
    pub glass: Rect,
}

impl Placement {
    /// Distances from the window's edges to the glass: left, top, right, bottom.
    pub fn margins(&self) -> [i32; 4] {
        [self.glass.left - self.window.left, self.glass.top - self.window.top, self.window.right - self.glass.right, self.window.bottom - self.glass.bottom]
    }

    /// The glass in the window's own coordinates: x, y, w, h.
    pub fn glass_in_window(&self) -> [f32; 4] {
        let [l, t, ..] = self.margins();
        [l as f32, t as f32, self.glass.width() as f32, self.glass.height() as f32]
    }
}

/// The three windows with their glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placements {
    pub left: Placement,
    pub middle: Placement,
    pub right: Placement,
}

/// Grows `glass` by `margin` on every side but keeps it inside `monitor` (a margin that would stick out of the screen holds nothing
/// that could be seen, and a window must not reach into the neighbouring monitor).
fn inflate_within(glass: Rect, left: i32, right: i32, top: i32, bottom: i32, monitor: Rect) -> Rect {
    Rect {
        left: (glass.left - left).max(monitor.left.min(glass.left)),
        top: (glass.top - top).max(monitor.top.min(glass.top)),
        right: (glass.right + right).min(monitor.right.max(glass.right)),
        bottom: (glass.bottom + bottom).min(monitor.bottom.max(glass.bottom)),
    }
}

/// The windows for these glass rectangles: every glass keeps `EDGE_MARGIN` around it (`SHADOW_MARGIN` with `shadow`; less where the
/// screen ends), the middle one `HEADROOM` above it for the icons that grow out of it and `MIDDLE_RESERVE` more on the left and the
/// right. The glass stays exactly where `islands` put it, so the gaps, the bottom margin and the band the toolbar reserves are
/// untouched: only the windows are bigger.
pub fn placements(islands: &Islands, monitor: Rect, scale: f32, shadow: bool) -> Placements {
    let edge = px(if shadow { SHADOW_MARGIN } else { EDGE_MARGIN }, scale);
    let (head, reserve) = (px(window_headroom(shadow), scale), px(MIDDLE_RESERVE, scale));
    let make = |glass: Rect, side: i32, top: i32| Placement { window: inflate_within(glass, side, side, top, edge, monitor), glass };
    let left = if islands.left.width() == 0 && islands.left.height() == 0 {
        Placement { window: islands.left, glass: islands.left }
    } else { make(islands.left, edge, edge) };
    Placements { left, middle: make(islands.middle, edge + reserve, head), right: make(islands.right, edge, edge) }
}

/// On a non-bottom edge, transparent headroom extends inward while the widening room runs along the edge.
pub fn placements_on_edge(islands: &Islands, monitor: Rect, scale: f32, shadow: bool, edge: DockEdge) -> Placements {
    let logical = Islands {
        left: edge_axes(islands.left, edge),
        middle: edge_axes(islands.middle, edge),
        right: edge_axes(islands.right, edge),
    };
    let p = placements(&logical, edge_axes(monitor, edge), scale, shadow);
    let physical = |p: Placement| Placement {
        window: edge_axes_back(p.window, edge),
        glass: edge_axes_back(p.glass, edge),
    };
    Placements { left: physical(p.left), middle: physical(p.middle), right: physical(p.right) }
}

/// How far the middle island's glass may widen on each side, device px: what its window reserves, and what the neighbouring islands
/// leave (their least gap is kept), never negative.
pub fn growth_room(islands: &Islands, scale: f32) -> i32 {
    let reserve = px(MIDDLE_RESERVE, scale);
    let gap = px(MIN_GAP, scale);
    let to_right = islands.right.left - gap - islands.middle.right;
    // A shared island widens only at the trailing end, so the Start row never moves under the pointer or its popup.
    if islands.left.width() == 0 && islands.left.height() == 0 {
        return reserve.min(to_right).max(0);
    }
    let to_left = islands.middle.left - (islands.left.right + gap);
    reserve.min(to_left).min(to_right).max(0)
}

pub fn growth_room_on_edge(islands: &Islands, scale: f32, edge: DockEdge) -> i32 {
    growth_room(&Islands {
        left: edge_axes(islands.left, edge),
        middle: edge_axes(islands.middle, edge),
        right: edge_axes(islands.right, edge),
    }, scale)
}

/// The width of the middle island for these item sizes (logical px, icons only, in order) and this many thin separators: the
/// padding on both sides, the items and a gap between every two neighbouring items (separators are items).
pub fn middle_width(icon_sizes: &[f32], separators: usize) -> f32 {
    middle_width_with_gap(icon_sizes, separators, icon_gap())
}

/// [`middle_width`] with the gap between the items given.
pub fn middle_width_with_gap(icon_sizes: &[f32], separators: usize, gap: f32) -> f32 {
    let items = icon_sizes.len() + separators;
    if items == 0 {
        return 2.0 * DOCK_PADDING;
    }
    2.0 * DOCK_PADDING + icon_sizes.iter().sum::<f32>() + separators as f32 * SEPARATOR_WIDTH + (items - 1) as f32 * gap
}

/// The band the application desktop toolbar asks for, device px thick.
pub fn reserved_thickness(scale: f32) -> i32 {
    px(reserved_height(), scale)
}

/// The area the islands are placed in: the primary monitor's work area with the band our own toolbar took out of it put back (the
/// islands float inside that band, so they must not be placed relative to the work area it left, or they would climb a band's
/// height up the screen and then again at every re-registration). `band` is the rectangle the toolbar reserved, if it did.
pub fn placement_area(work: Rect, band: Option<Rect>, monitor: Rect) -> Rect {
    match band {
        Some(b) if b.bottom > work.bottom && b.bottom <= monitor.bottom => Rect { bottom: b.bottom, ..work },
        _ => work,
    }
}

pub fn placement_area_on_edge(work: Rect, band: Option<Rect>, monitor: Rect, edge: DockEdge) -> Rect {
    edge_axes_back(placement_area(edge_axes(work, edge), band.map(|b| edge_axes(b, edge)), edge_axes(monitor, edge)), edge)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_dock_leaves_no_left_gap_and_keeps_the_right_island() {
        // An offset, 150% monitor with a short run along either edge and a separately scaled status island.
        let work = Rect::new(-1100, -100, 0, 900);
        let widths = Widths { left: 390.0, middle: 490.0, right: 220.0 };
        for edge in [DockEdge::Bottom, DockEdge::Right, DockEdge::Left, DockEdge::Top] {
            let original = islands_sized_on_edge(work, 1.5, 1.2, widths, true, edge, false, None);
            let joined = two_islands_on_edge(work, 1.5, 1.2, widths, true, edge, false);
            let middle = edge_axes(joined.middle, edge);
            let right = edge_axes(joined.right, edge);
            assert_eq!(joined.right, original.right);
            assert_eq!((joined.left.width(), joined.left.height()), (0, 0));
            let left_window = placements_on_edge(&joined, work, 1.5, false, edge).left.window;
            assert_eq!(left_window, joined.left, "no invisible window margins where the left island used to be");
            assert_eq!(middle.left, edge_axes(work, edge).left + px(MARGIN_SIDE, 1.5));
            assert_eq!(middle.right + px(MIN_GAP, 1.5), right.left);
            assert!(work.covers(&joined.middle));
            assert_eq!(growth_room_on_edge(&joined, 1.5, edge), 0);
        }
    }

    #[test]
    fn the_shared_dock_can_widen_only_toward_the_status_island() {
        let work = Rect::new(0, 0, 1920, 1080);
        let widths = Widths { left: 280.0, middle: 330.0, right: 200.0 };
        let joined = two_islands_on_edge(work, 1.25, 1.0, widths, false, DockEdge::Bottom, false);
        assert_eq!(joined.middle.width(), px(widths.left, 1.25) + px(widths.middle, 1.25));
        let growth = growth_room(&joined, 1.25);
        assert!(growth > 0);
        let window = placements(&joined, work, 1.25, false).middle.window;
        assert!(joined.middle.right + growth < window.right);
        assert!(joined.middle.right + growth <= joined.right.left - px(MIN_GAP, 1.25));
    }


    const W: Widths = Widths { left: 330.0, middle: 600.0, right: 280.0 };

    #[test]
    fn bottom_apps_can_start_next_to_the_left_island() {
        // (issue 2004; after vtinev's test in pull request 2021)
        for width in [1920, 900] {
            let work = Rect::from_xywh(-1920, 0, width, 1080);
            let place = |edge, left| islands_sized_on_edge(work, 1.25, 1.0, W, false, edge, left, None);
            let centred = place(DockEdge::Bottom, false);
            let aligned = place(DockEdge::Bottom, true);
            assert_eq!(aligned.left, centred.left);
            assert_eq!(aligned.right, centred.right);
            assert_eq!(aligned.middle.width(), centred.middle.width());
            assert!(aligned.middle.right <= aligned.right.left - px(MIN_GAP, 1.25));
            if width == 1920 {
                assert!(aligned.middle.left < centred.middle.left);
                // the room the glass widens into while the icons grow is kept on the left side too
                assert_eq!(aligned.middle.left, aligned.left.right + px(MIN_GAP, 1.25) + px(MIDDLE_RESERVE, 1.25));
                assert_eq!(growth_room(&aligned, 1.25), px(MIDDLE_RESERVE, 1.25));
            } else {
                // a narrow screen: the island takes what is left, never over its neighbours
                assert!(aligned.middle.left >= aligned.left.right + px(MIN_GAP, 1.25));
            }
            assert_eq!(place(DockEdge::Right, true), place(DockEdge::Right, false));
        }
    }

    #[test]
    fn start_and_the_apps_can_be_centred_together() {
        // (issue 971)
        for width in [1920, 900] {
            let work = Rect::from_xywh(-1920, 0, width, 1080);
            let place = |edge, apps_left, centred_left| islands_sized_on_edge(work, 1.25, 1.0, W, false, edge, apps_left, centred_left);
            let usual = place(DockEdge::Bottom, false, None);
            let moved = place(DockEdge::Bottom, false, Some(LEFT_CENTRE_SPACE));
            // the right island stays, every island keeps its size and height, and nothing comes closer than the least gap
            assert_eq!(moved.right, usual.right);
            assert_eq!((moved.left.width(), moved.left.top, moved.left.bottom), (usual.left.width(), usual.left.top, usual.left.bottom));
            assert_eq!(moved.middle.width(), usual.middle.width());
            assert_eq!((moved.middle.top, moved.middle.bottom), (usual.middle.top, usual.middle.bottom));
            assert!(moved.left.left >= work.left + px(MARGIN_SIDE, 1.25));
            assert!(moved.left.right + px(MIN_GAP, 1.25) <= moved.middle.left);
            assert!(moved.middle.right + px(MIN_GAP, 1.25) <= moved.right.left);
            if width == 1920 {
                // Start right before the apps, keeping the room the glass widens into while the icons grow
                assert_eq!(moved.left.right, moved.middle.left - px(MIN_GAP, 1.25) - px(MIDDLE_RESERVE, 1.25));
                assert_eq!(growth_room(&moved, 1.25), px(MIDDLE_RESERVE, 1.25));
                // and the two centred together on the screen
                assert!(((moved.left.left + moved.middle.right) - (work.left + work.right)).abs() <= 1);
            } else {
                // a narrow screen: no room to centre anything, so the Dock is laid out as usual
                assert_eq!(moved, usual);
            }
            // no effect on the right edge, and the apps on the left already stand beside the left island
            assert_eq!(place(DockEdge::Right, false, Some(LEFT_CENTRE_SPACE)), place(DockEdge::Right, false, None));
            assert_eq!(place(DockEdge::Bottom, true, Some(LEFT_CENTRE_SPACE)), place(DockEdge::Bottom, true, None));
        }
    }

    #[test]
    fn the_space_between_start_and_the_apps_is_the_chosen_one() {
        // (issue 971: "their gap should be just 20px")
        let work = Rect::from_xywh(-1920, 0, 1920, 1080);
        let place = |space| islands_sized_on_edge(work, 1.25, 1.0, W, false, DockEdge::Bottom, false, Some(space));
        let close = place(20.0);
        assert_eq!(close.middle.left - close.left.right, px(20.0, 1.25));
        assert!(((close.left.left + close.middle.right) - (work.left + work.right)).abs() <= 1, "still centred together");
        // a smaller space leaves the icons less room to grow on that side, and so on both (the smaller side counts)
        assert_eq!(growth_room(&close, 1.25), px(20.0, 1.25) - px(MIN_GAP, 1.25));
        // "Touching" is glass against glass (issue 3158; it used to stop at the least gap between two islands)
        let closest = place(0.0);
        assert_eq!(closest.middle.left, closest.left.right);
        assert!(((closest.left.left + closest.middle.right) - (work.left + work.right)).abs() <= 1, "still centred together");
        assert_eq!(growth_room(&closest, 1.25), 0);
    }

    #[test]
    fn the_space_beside_start_counts_with_the_apps_on_the_left() {
        // (issue 3158; MCcover's pull request 2850 did this down to the least gap)
        for width in [1920, 900] {
            let work = Rect::from_xywh(-1920, 0, width, 1080);
            let place = |space: Option<f32>| islands_sized_on_edge(work, 1.25, 1.0, W, false, DockEdge::Bottom, true, space);
            let usual = place(None);
            // the default is what it always was, to the pixel
            assert_eq!(place(Some(LEFT_CENTRE_SPACE)), usual);
            // (64: more than the default, as a hand-edited file can hold; the icons then have their whole room and no more)
            for space in [-10.0, 0.0, 8.0, 20.0, 64.0] {
                let i = place(Some(space));
                // only the apps move: the side islands stay, and the apps keep their size and never reach the right island
                assert_eq!((i.left, i.right, i.middle.width()), (usual.left, usual.right, usual.middle.width()), "{space}");
                assert!(i.middle.right + px(MIN_GAP, 1.25) <= i.right.left, "{space}");
                if width == 1920 {
                    assert_eq!(i.middle.left - i.left.right, px(space, 1.25), "{space}");
                } else {
                    // a narrow screen: no wider than the room that is there
                    assert!(i.middle.left - i.left.right <= px(space.max(MIN_GAP), 1.25), "{space}");
                }
                // the icons grow into what the space leaves beyond the least gap, never into less than nothing
                let room = if width == 1920 { px((space - MIN_GAP).clamp(0.0, MIDDLE_RESERVE), 1.25) } else { 0 };
                assert_eq!(growth_room(&i, 1.25), room, "{space}");
            }
            // touching islands share an edge and no pixel: a drop at the seam belongs to the apps alone
            let i = place(Some(0.0));
            let (x, y) = (i.left.right, i.left.bottom - 1);
            assert!(i.middle.contains(x, y) && !i.left.contains(x, y));
            assert!(i.left.contains(x - 1, y) && !i.middle.contains(x - 1, y));
            // no effect on the right edge
            let side = |space| islands_sized_on_edge(work, 1.25, 1.0, W, false, DockEdge::Right, true, space);
            assert_eq!(side(Some(0.0)), side(None));
        }
    }

    #[test]
    fn the_unified_dock_joins_the_three_islands_without_a_gap() {
        let work = Rect::from_xywh(0, 0, 1920, 1080);
        let i = islands_on_edge(work, 1.0, W, SIDE_HEIGHT, DockEdge::Bottom);
        let j = joined(i, DockEdge::Bottom);
        assert_eq!(j.left.right, j.middle.left, "no room between the left island and the middle");
        assert_eq!(j.middle.right, j.right.left, "none between the middle and the right one");
        // nothing was resized or moved but the side islands: the middle stays exactly where it was
        assert_eq!(j.middle, i.middle);
        assert_eq!((j.left.width(), j.right.width()), (i.left.width(), i.right.width()));
        assert_eq!((j.left.top, j.left.bottom), (i.left.top, i.left.bottom));
        // the room to widen is gone: the magnified icons make room among themselves instead
        assert_eq!(growth_room(&j, 1.0), 0);
        // a right-edge dock joins one under the other
        let v = islands_on_edge(Rect::new(-1920, 100, 0, 1540), 1.0, W, SIDE_HEIGHT, DockEdge::Right);
        let vj = joined(v, DockEdge::Right);
        assert_eq!(vj.left.bottom, vj.middle.top);
        assert_eq!(vj.middle.bottom, vj.right.top);
        assert_eq!((vj.left.height(), vj.right.height()), (v.left.height(), v.right.height()));
        assert_eq!(vj.middle, v.middle);
        // (issue 1996: on every edge the one Dock is whole, centred along its edge and stands as far from it as the three did)
        for area in [work, Rect::new(-1920, 100, 0, 1540)] {
            for edge in [DockEdge::Bottom, DockEdge::Right, DockEdge::Left, DockEdge::Top] {
                let i = islands_on_edge(area, 1.0, W, SIDE_HEIGHT, edge);
                let c = joined_centred(i, area, 1.0, edge);
                let (l, m, r, a) = (edge_axes(c.left, edge), edge_axes(c.middle, edge), edge_axes(c.right, edge), edge_axes(area, edge));
                assert_eq!((l.right, m.right), (m.left, r.left), "{edge:?}");
                assert_eq!((l.bottom, m.bottom, r.bottom), (a.bottom - px(MARGIN_BOTTOM, 1.0), a.bottom - px(MARGIN_BOTTOM, 1.0), a.bottom - px(MARGIN_BOTTOM, 1.0)), "{edge:?}");
                assert!(((l.left - a.left) - (a.right - r.right)).abs() <= 1, "{edge:?}");
                assert!(area.covers(&c.left) && area.covers(&c.middle) && area.covers(&c.right), "{edge:?}");
            }
        }
    }

    #[test]
    fn right_edge_uses_the_same_geometry_without_overlap_or_coordinate_drift() {
        let work = Rect::new(-1920, 100, 0, 1540);
        let widths = Widths { left: 120.0, middle: 600.0, right: 200.0 };
        for scale in [0.85, 1.0, 1.25, 1.5] {
            let i = islands_on_edge(work, scale, widths, SIDE_HEIGHT, DockEdge::Right);
            assert_eq!(i.left.right, -px(MARGIN_BOTTOM, scale));
            assert_eq!(i.middle.right, i.left.right);
            assert_eq!(i.right.right, i.left.right);
            assert_eq!(i.middle.width(), px(MIDDLE_HEIGHT, scale));
            assert!(i.left.bottom + px(MIN_GAP, scale) <= i.middle.top);
            assert!(i.middle.bottom + px(MIN_GAP, scale) <= i.right.top);
            let p = placements_on_edge(&i, work, scale, false, DockEdge::Right);
            assert!(p.middle.window.covers(&i.middle));
            assert!(work.covers(&p.middle.window));
            assert!(p.middle.window.left < i.middle.left);
            assert_eq!(edge_axes(edge_axes(i.middle, DockEdge::Right), DockEdge::Right), i.middle);
            assert_eq!(growth_room_on_edge(&i, scale, DockEdge::Right), growth_room(&islands_with(edge_axes(work, DockEdge::Right), scale, widths, SIDE_HEIGHT), scale));
        }
        let reserve = Rect::new(-80, 100, 0, 1540);
        let usable = Rect::new(-1920, 100, -80, 1540);
        assert_eq!(placement_area_on_edge(usable, Some(reserve), work, DockEdge::Right), work);
    }

    #[test]
    fn left_and_top_edges_use_the_same_geometry_mirrored() {
        // (issue 1996: the left edge is the right edge's mirror — a column against the screen's left, islands apart along
        // the height; the top edge is the bottom's mirror — a bar against the screen's top)
        let work = Rect::new(0, 0, 1920, 1080);
        let widths = Widths { left: 120.0, middle: 600.0, right: 200.0 };
        for scale in [0.85, 1.0, 1.25, 1.5] {
            // left: side islands are columns against the left edge, in top/middle/bottom order
            let i = islands_on_edge(work, scale, widths, SIDE_HEIGHT, DockEdge::Left);
            assert_eq!(i.left.left, px(MARGIN_BOTTOM, scale), "left edge, scale {scale}");
            assert_eq!(i.middle.left, i.left.left);
            assert_eq!(i.right.left, i.left.left);
            assert_eq!(i.middle.width(), px(MIDDLE_HEIGHT, scale));
            assert!(i.left.bottom + px(MIN_GAP, scale) <= i.middle.top, "left edge gap, scale {scale}");
            assert!(i.middle.bottom + px(MIN_GAP, scale) <= i.right.top, "left edge gap, scale {scale}");
            let p = placements_on_edge(&i, work, scale, false, DockEdge::Left);
            assert!(p.middle.window.covers(&i.middle));
            assert!(work.covers(&p.middle.window));
            assert!(p.middle.window.right > i.middle.right);
            assert_eq!(edge_axes_back(edge_axes(i.middle, DockEdge::Left), DockEdge::Left), i.middle);
            assert_eq!(growth_room_on_edge(&i, scale, DockEdge::Left), growth_room(&islands_with(edge_axes(work, DockEdge::Left), scale, widths, SIDE_HEIGHT), scale));

            // top: a bar against the top edge, exactly the bottom edge's geometry with the top and bottom exchanged
            let t = islands_on_edge(work, scale, widths, SIDE_HEIGHT, DockEdge::Top);
            let b = islands_on_edge(work, scale, widths, SIDE_HEIGHT, DockEdge::Bottom);
            let flip = |r: Rect| Rect::new(r.left, work.bottom - r.bottom, r.right, work.bottom - r.top);
            assert_eq!(t.left, flip(b.left), "top mirrors bottom, scale {scale}");
            assert_eq!(t.middle, flip(b.middle));
            assert_eq!(t.right, flip(b.right));
            let p = placements_on_edge(&t, work, scale, false, DockEdge::Top);
            assert!(p.middle.window.covers(&t.middle));
            assert!(work.covers(&p.middle.window));
            assert!(p.middle.window.bottom > t.middle.bottom);
            assert_eq!(edge_axes_back(edge_axes(t.middle, DockEdge::Top), DockEdge::Top), t.middle);
            assert_eq!(growth_room_on_edge(&t, scale, DockEdge::Top), growth_room(&b, scale));
        }
        // the reserved band at the left edge is put back to the whole monitor, as at the right
        let reserve = Rect::new(0, 0, 80, 1080);
        let usable = Rect::new(80, 0, 1920, 1080);
        assert_eq!(placement_area_on_edge(usable, Some(reserve), work, DockEdge::Left), work);
        // and at the top
        let reserve = Rect::new(0, 0, 1920, 80);
        let usable = Rect::new(0, 80, 1920, 1080);
        assert_eq!(placement_area_on_edge(usable, Some(reserve), work, DockEdge::Top), work);
    }

    #[test]
    fn an_islands_drawing_keeps_its_foot_at_the_docks_edge() {
        // a window 200 x 100 along and across the edge, with margins 10 and 20 along, 30 inward and 4 at the edge
        let logical = [10.0, 30.0, 20.0, 4.0];
        for (edge, size, margins) in [
            (DockEdge::Bottom, (200.0, 100.0), [10.0, 30.0, 20.0, 4.0]),
            (DockEdge::Top, (200.0, 100.0), [10.0, 4.0, 20.0, 30.0]),
            (DockEdge::Right, (100.0, 200.0), [30.0, 10.0, 4.0, 20.0]),
            (DockEdge::Left, (100.0, 200.0), [4.0, 10.0, 30.0, 20.0]),
        ] {
            assert_eq!(view_margins(margins, edge), logical, "{edge:?}");
            // the glass inside those margins is the window less its own margins on every edge
            let glass = view_box([10.0, 30.0, 170.0, 66.0], size, edge);
            assert_eq!(glass, [margins[0], margins[1], size.0 - margins[0] - margins[2], size.1 - margins[1] - margins[3]], "{edge:?}");
            // and a click on a box finds it again: its middle maps back to the logical middle
            let icon = view_box([40.0, 50.0, 44.0, 32.0], size, edge);
            assert_eq!(view_point((icon[0] + icon[2] / 2.0, icon[1] + icon[3] / 2.0), size, edge), (62.0, 66.0), "{edge:?}");
        }
    }

    #[test]
    fn edge_axes_round_trip_on_every_edge() {
        // (the conversion pair must be exact inverses on all four edges: the left edge's transpose negates, so applying
        // `edge_axes` twice there would mirror the rectangle — `edge_axes_back` is the way back)
        let rects = [Rect::new(0, 0, 1920, 1080), Rect::new(-1920, 100, 0, 1540), Rect::new(12, 34, 340, 60)];
        for edge in [DockEdge::Bottom, DockEdge::Right, DockEdge::Left, DockEdge::Top] {
            for r in rects {
                assert_eq!(edge_axes_back(edge_axes(r, edge), edge), r, "{edge:?}");
            }
        }
    }

    #[test]
    fn bottom_edge_layout_is_exactly_the_existing_layout() {
        let work = Rect::new(-2560, 0, 0, 1440);
        for scale in [1.0, 1.25, 1.5] {
            let old = islands_with(work, scale, W, SIDE_HEIGHT);
            let next = islands_on_edge(work, scale, W, SIDE_HEIGHT, DockEdge::Bottom);
            assert_eq!(next, old);
            assert_eq!(placements_on_edge(&next, work, scale, false, DockEdge::Bottom), placements(&old, work, scale, false));
            assert_eq!(growth_room_on_edge(&next, scale, DockEdge::Bottom), growth_room(&old, scale));
        }
    }

    #[test]
    fn rounding_is_per_number() {
        assert_eq!(px(10.0, 1.25), 13); // 12.5 rounds up
        assert_eq!(px(12.0, 1.5), 18);
        assert_eq!(px(72.0, 1.0), 72);
        assert_eq!(px(0.0, 3.0), 0);
    }

    /// The setting for side islands as tall as the dock: they reach as high as the middle one and nothing else moves.
    #[test]
    fn tall_side_islands_reach_as_high_as_the_middle_one_and_nothing_else_moves() {
        assert_eq!((side_height(false), side_height(true)), (SIDE_HEIGHT, MIDDLE_HEIGHT));
        for (work, scale) in [(Rect::new(0, 0, 1920, 1032), 1.0f32), (Rect::new(0, 0, 2560, 1392), 1.25), (Rect::new(-1920, 0, 0, 1040), 1.5), (Rect::new(0, 0, 1366, 728), 0.9)] {
            let usual = islands(work, scale, W);
            assert_eq!(islands_with(work, scale, W, side_height(false)), usual, "the usual height is the layout as it was");
            let tall = islands_with(work, scale, W, side_height(true));
            assert_eq!(tall.middle, usual.middle);
            for (t, u) in [(tall.left, usual.left), (tall.right, usual.right)] {
                assert_eq!((t.left, t.right, t.bottom), (u.left, u.right, u.bottom));
                assert_eq!((t.top, t.height()), (tall.middle.top, tall.middle.height()), "one height, one line");
            }
        }
    }

    #[test]
    fn full_hd_at_100_percent() {
        // a 1920x1080 monitor with the Windows taskbar (48 px) visible: the work area ends at 1032
        let work = Rect::new(0, 0, 1920, 1032);
        let i = islands(work, 1.0, W);
        assert_eq!(i.left, Rect::new(12, 1032 - 4 - 48, 12 + 330, 1032 - 4));
        assert_eq!(i.right, Rect::new(1920 - 12 - 280, 1032 - 4 - 48, 1920 - 12, 1032 - 4));
        assert_eq!(i.middle, Rect::new(660, 1032 - 4 - 72, 1260, 1032 - 4));
        for r in [i.left, i.middle, i.right] {
            assert_eq!(r.bottom, 1028, "every bottom is 4 px above the work area's bottom");
        }
        assert_eq!((i.left.height(), i.middle.height(), i.right.height()), (48, 72, 48));
        // centred
        assert_eq!(i.middle.left + i.middle.right, work.left + work.right);
    }

    #[test]
    fn scales_with_the_dpi_and_follows_an_offset_work_area() {
        // a second work area origin (a monitor to the left of the primary can make others negative; here the work area starts at 100)
        let work = Rect::new(100, 50, 100 + 2880, 50 + 1580);
        let i = islands(work, 1.5, W);
        assert_eq!(i.left.left, 100 + 18);
        assert_eq!(i.left.height(), 72);
        assert_eq!(i.middle.height(), 108);
        assert_eq!(i.right.right, 100 + 2880 - 18);
        assert_eq!(i.middle.bottom, 50 + 1580 - 6);
        assert_eq!(i.left.width(), 495);
        assert_eq!(i.middle.width(), 900);
    }

    #[test]
    fn auto_hide_taskbar_means_the_work_area_is_the_monitor() {
        let i = islands(Rect::new(0, 0, 2560, 1440), 1.0, W);
        assert_eq!(i.middle.bottom, 1436);
    }

    #[test]
    fn a_narrow_screen_squeezes_only_the_middle() {
        let work = Rect::new(0, 0, 1000, 700);
        let i = islands(work, 1.0, W);
        // 12 + 330 + 8 .. 1000 - 12 - 280 - 8 = 350 .. 700: 350 px of room
        assert_eq!(i.left.width(), 330);
        assert_eq!(i.right.width(), 280);
        assert_eq!(i.middle.left, 350);
        assert_eq!(i.middle.right, 700);
        assert!(i.middle.left >= i.left.right + 8 && i.right.left >= i.middle.right + 8);
    }

    #[test]
    fn a_middle_that_cannot_be_centred_is_shifted_not_overlapped() {
        // the left island is much wider than the right one: the centred middle would run into it
        let work = Rect::new(0, 0, 1400, 800);
        let i = islands(work, 1.0, Widths { left: 700.0, middle: 500.0, right: 100.0 });
        assert!(i.middle.left >= i.left.right + 8, "{i:?}");
        assert!(i.middle.right <= i.right.left - 8, "{i:?}");
        assert_eq!(i.middle.width(), 500);
        // and nothing fits at all: the middle shrinks to nothing rather than going negative
        let tiny = islands(Rect::new(0, 0, 500, 300), 1.0, Widths { left: 400.0, middle: 500.0, right: 400.0 });
        assert_eq!(tiny.middle.width(), 0);
    }

    #[test]
    fn middle_width_counts_padding_items_and_gaps() {
        assert_eq!(middle_width(&[], 0), 24.0);
        assert_eq!(middle_width(&[44.0], 0), 24.0 + 44.0);
        // three icons, one separator, two more icons: 6 items, 5 gaps
        let sizes = [44.0; 5];
        assert_eq!(middle_width(&sizes, 1), 24.0 + 220.0 + 1.0 + 50.0);
    }

    #[test]
    fn the_panels_start_with_windows_own_corners() {
        // (no test sets the radius itself: tests run side by side)
        assert_eq!(panel_radius(), PANEL_RADIUS);
        assert!((0.0..=PANEL_RADIUS_MAX).contains(&PANEL_RADIUS));
    }

    #[test]
    fn the_search_field_goes_with_the_panels_unless_it_has_its_own_corners() {
        assert_eq!(field_radius(34.0), 17.0, "fully round until something is chosen");
        for (panel, radius) in [(0.0, 0.0), (4.0, 8.5), (8.0, 17.0), (24.0, 17.0)] {
            assert_eq!(field_radius_of(34.0, FIELD_LIKE_PANELS, panel), radius, "panels of {panel}");
        }
        assert_eq!(field_radius_of(34.0, 4, 24.0), 4.0, "its own choice wins");
        assert_eq!(field_radius_of(34.0, 100, 0.0), 17.0, "never more than fully round");
    }

    #[test]
    fn the_chosen_icon_gap_widens_every_gap_and_only_the_gaps() {
        // (no test sets the gap itself: tests run side by side and the others measure with the dock's own)
        let sizes = [44.0; 5];
        assert_eq!(middle_width_with_gap(&sizes, 1, ICON_GAP), middle_width(&sizes, 1));
        assert_eq!(middle_width_with_gap(&sizes, 1, 20.0), 24.0 + 220.0 + 1.0 + 100.0);
        assert_eq!(middle_width_with_gap(&[44.0], 0, 20.0), 24.0 + 44.0, "one item has no gap");
        assert_eq!(middle_width_with_gap(&[], 0, 20.0), 24.0);
        assert!((ICON_GAP_RANGE.0..=ICON_GAP_RANGE.1).contains(&ICON_GAP));
    }

    #[test]
    fn the_band_is_put_back_into_the_placement_area() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        let band = Rect::new(0, 940, 1920, 1032); // we took 92 px above a 48 px taskbar
        let work_after = Rect::new(0, 0, 1920, 940);
        let a = placement_area(work_after, Some(band), monitor);
        assert_eq!(a.bottom, 1032);
        assert_eq!(placement_area(Rect::new(0, 0, 1920, 1032), None, monitor).bottom, 1032);
        // a band that does not belong to this work area (stale, below the monitor) is ignored
        assert_eq!(placement_area(work_after, Some(Rect::new(0, 990, 1920, 1200)), monitor), work_after);
        // the work area has not shrunk yet (registered but not applied): nothing to put back
        assert_eq!(placement_area(Rect::new(0, 0, 1920, 1032), Some(band), monitor).bottom, 1032);
    }

    #[test]
    fn the_islands_sit_on_the_monitors_bottom_edge_while_the_host_owns_it() {
        // the host hid Explorer's taskbar (48 px strip) and took the edge: its band is the bottom strip of the monitor
        let monitor = Rect::new(0, 0, 2560, 1440);
        let edge = Rect::new(0, 1362, 2560, 1440);
        // the work area still has the hidden taskbar's strip, then the host's own work area, then none at all (dock_reserve off)
        for work in [Rect::new(0, 0, 2560, 1392), Rect::new(0, 0, 2560, 1362), Rect::new(0, 0, 2560, 1314)] {
            assert_eq!(placement_area(work, Some(edge), monitor).bottom, 1440, "{work:?}");
        }
        // dock_reserve off: an empty strip at the very bottom; the work area is the monitor or still the strip's
        let none = Rect::new(0, 1440, 2560, 1440);
        assert_eq!(placement_area(Rect::new(0, 0, 2560, 1392), Some(none), monitor).bottom, 1440);
        assert_eq!(placement_area(monitor, Some(none), monitor).bottom, 1440);
        // the islands' glass then ends 4 px above the screen's bottom, as it does on a monitor with an auto-hiding taskbar
        let i = islands(placement_area(Rect::new(0, 0, 2560, 1392), Some(edge), monitor), 1.0, W);
        assert_eq!(i.middle.bottom, 1436);
    }

    #[test]
    fn reserved_band_is_the_dock_plus_its_margins() {
        assert_eq!(reserved_thickness(1.0), 80);
        assert_eq!(reserved_thickness(2.0), 160);
    }

    const MONITOR: Rect = Rect::new(0, 0, 1920, 1080);

    #[test]
    fn the_glass_stays_exactly_where_it_was_and_only_the_windows_grow() {
        for shadow in [false, true] {
            for (work, scale) in [(Rect::new(0, 0, 1920, 1032), 1.0), (Rect::new(100, 50, 2980, 1630), 1.5), (Rect::new(0, 0, 2560, 1440), 1.0)] {
                let i = islands(work, scale, W);
                let monitor = Rect::new(work.left.min(0), work.top.min(0), work.right, work.bottom + 48);
                let p = placements(&i, monitor, scale, shadow);
                assert_eq!((p.left.glass, p.middle.glass, p.right.glass), (i.left, i.middle, i.right), "the visible glass is where it always was");
                for pl in [p.left, p.middle, p.right] {
                    assert!(pl.window.covers(&pl.glass));
                    assert_eq!(pl.glass_in_window()[2] as i32, pl.glass.width());
                    let [l, t, r, b] = pl.margins();
                    assert!(l >= 0 && t >= 0 && r >= 0 && b >= 0);
                    assert_eq!(pl.window.width(), l + pl.glass.width() + r);
                }
                // the bottom of every glass is still 10 px above the work area's bottom
                assert_eq!(p.middle.glass.bottom, work.bottom - px(MARGIN_BOTTOM, scale));
            }
        }
    }

    #[test]
    fn the_windows_keep_a_little_room_and_the_middle_one_the_headroom_and_the_widening() {
        let work = Rect::new(0, 0, 1920, 1032);
        let i = islands(work, 1.0, W);
        let p = placements(&i, MONITOR, 1.0, false);
        // the left island is 12 px from the screen's edge: its window stops at the edge, the other sides keep the edge margin
        assert_eq!(p.left.margins(), [4, 4, 4, 4]);
        assert_eq!(p.right.margins(), [4, 4, 4, 4]);
        // the middle: the edge margin and 40 for the widening on each side, 34 above (growing and bouncing icons), 4 below
        assert_eq!(p.middle.margins(), [44, 34, 44, 4]);
        assert_eq!(p.middle.window, Rect::new(660 - 44, 1028 - 72 - 34, 1260 + 44, 1028 + 4));
        // at 150 % the margins scale like everything else
        let i15 = islands(Rect::new(0, 0, 2880, 1548), 1.5, W);
        let p15 = placements(&i15, Rect::new(0, 0, 2880, 1620), 1.5, false);
        assert_eq!(p15.middle.margins(), [66, 51, 66, 6]);
        // with the shadow switched on every side keeps room for it, the middle one the reserve on top
        let s = placements(&i, MONITOR, 1.0, true);
        assert_eq!(s.left.margins(), [12, 28, 28, 28], "12 px from the screen's edge: the window stops there");
        assert_eq!(s.right.margins(), [28, 28, 12, 28]);
        assert_eq!(s.middle.margins(), [68, 34, 68, 28]);
        // a window with a margin is much smaller than one that holds a shadow: what the default saves
        let area = |r: Rect| r.width() * r.height();
        assert!(area(p.left.window) * 2 < area(s.left.window), "{} vs {}", area(p.left.window), area(s.left.window));
    }

    #[test]
    fn a_margin_never_reaches_past_the_monitor() {
        // an auto-hiding taskbar: the work area is the monitor, the glass is 4 px above its bottom
        let monitor = Rect::new(0, 0, 2560, 1440);
        for shadow in [false, true] {
            let p = placements(&islands(monitor, 1.0, W), monitor, 1.0, shadow);
            for pl in [p.left, p.middle, p.right] {
                assert!(monitor.covers(&pl.window), "{pl:?}");
            }
            let want = if shadow { 28 } else { 4 };
            assert_eq!(p.middle.margins()[3], want.min(4), "the margin below is at most the 4 px the glass floats above the screen's edge");
        }
        // a monitor that is not at the origin
        let second = Rect::new(-1920, 0, 0, 1080);
        let q = placements(&islands(Rect::new(-1920, 0, 0, 1032), 1.0, W), second, 1.0, true);
        assert!(second.covers(&q.left.window) && second.covers(&q.middle.window) && second.covers(&q.right.window));
    }

    #[test]
    fn the_headroom_holds_the_biggest_icon_and_the_reserve_holds_the_widening() {
        // an icon at 1.55 stands 12 px (the baseline) above the island's bottom: how far does it reach over the glass's top edge?
        let over = 12.0 + ICON_REST * 1.55 - MIDDLE_HEIGHT;
        assert!(over > 0.0 && over + 1.0 <= HEADROOM, "{over} px over the glass (and a pixel of the region's slack), the headroom is {HEADROOM}");
        // the glass's edge and the region's slack fit the edge margin
        const { assert!(EDGE_MARGIN >= 2.0 && HEADROOM <= SHADOW_MARGIN) };
        // the shadow: 4 px down and 22 px of fall-off
        const { assert!(SHADOW_MARGIN >= 4.0 + 22.0) };
    }

    /// Issue 190: the window holds the biggest icon with the names under it AND the first bounce of a start on top, with and without
    /// the shadow (the bounce's height and the label line are the dock view's: 10 and 13).
    #[test]
    fn the_window_holds_a_grown_icon_with_names_bouncing() {
        let over = 12.0 + 13.0 + ICON_REST * 1.55 + 10.0 - MIDDLE_HEIGHT;
        for shadow in [false, true] {
            assert!(over + 1.0 <= window_headroom(shadow), "{over} px over the glass, the window has {}", window_headroom(shadow));
        }
    }

    #[test]
    fn the_glass_widens_only_into_free_room() {
        let i = islands(Rect::new(0, 0, 1920, 1032), 1.0, W);
        assert_eq!(growth_room(&i, 1.0), 40, "plenty of room: what the window reserves");
        assert_eq!(growth_room(&islands(Rect::new(0, 0, 2880, 1548), 1.5, W), 1.5), 60, "the reserve scales with the monitor");
        // a squeezed middle island has no room to widen
        let tight = islands(Rect::new(0, 0, 1000, 700), 1.0, W);
        assert_eq!(growth_room(&tight, 1.0), 0);
        // a little room is a little growth
        let some = islands(Rect::new(0, 0, 1000, 700), 1.0, Widths { left: 330.0, middle: 280.0, right: 280.0 });
        let room = growth_room(&some, 1.0);
        assert_eq!(room, 10);
        assert!(some.middle.left - room >= some.left.right + 8 && some.middle.right + room <= some.right.left - 8, "never closer than the least gap");
    }

    #[test]
    fn rect_helpers() {
        let r = Rect::from_xywh(10, 20, 30, 40);
        assert_eq!((r.width(), r.height()), (30, 40));
        assert!(r.contains(10, 20) && !r.contains(40, 20) && !r.contains(10, 60));
        assert!(Rect::new(0, 0, 100, 100).covers(&r));
        assert!(!r.covers(&Rect::new(0, 0, 100, 100)));
    }

    #[test]
    fn islands_sized_scales_side_islands_independently_and_matches_when_equal() {
        let work = Rect::new(0, 0, 1920, 1080);
        for edge in [DockEdge::Bottom, DockEdge::Right, DockEdge::Left, DockEdge::Top] {
            for tall in [false, true] {
                assert_eq!(
                    islands_sized_on_edge(work, 1.25, 1.25, W, tall, edge, false, None),
                    islands_on_edge(work, 1.25, W, side_height(tall), edge),
                    "equal scales must match islands_on_edge ({edge:?}, tall={tall})"
                );
            }
        }
        // middle at 75%, side islands at 125%: middle stays 75%, sides grow to 125%, all share the same baseline
        let scaled = islands_sized(work, 0.75, 1.25, W, false);
        let base = islands(work, 0.75, W);
        assert_eq!(scaled.middle.height(), base.middle.height());
        assert_eq!(scaled.middle.width(), base.middle.width());
        assert_eq!(scaled.left.bottom, scaled.middle.bottom);
        assert_eq!(scaled.right.bottom, scaled.middle.bottom);
        assert_eq!(scaled.left.height(), px(SIDE_HEIGHT, 1.25));
        assert_eq!(scaled.left.width(), px(W.left, 1.25));
        assert_eq!(scaled.right.width(), px(W.right, 1.25));
        assert!(scaled.left.height() > scaled.middle.height(), "125% sides (60 px) exceed 75% middle (54 px)");
        // with side_tall on, side islands never shrink below their own scaled height
        let tall_scaled = islands_sized(work, 0.75, 1.25, W, true);
        assert_eq!(tall_scaled.left.height(), px(SIDE_HEIGHT, 1.25));
        // when middle (100% = 72 px) is taller than side (125% = 60 px), side_tall grows side islands to 72 px
        let tall_grown = islands_sized(work, 1.0, 1.25, W, true);
        assert_eq!(tall_grown.left.height(), px(MIDDLE_HEIGHT, 1.0));
        // right edge (vertical dock): unequal scales align along the right edge without overlap, and enlarged side islands keep full
        // MIDDLE_HEIGHT width in their own scale so vertical content (like the clock) is never squeezed into a narrow 48-unit column
        let right_edge = islands_sized_on_edge(work, 0.75, 1.25, Widths { left: 120.0, middle: 400.0, right: 120.0 }, true, DockEdge::Right, false, None);
        assert_eq!(right_edge.left.right, right_edge.middle.right);
        assert_eq!(right_edge.right.right, right_edge.middle.right);
        assert_eq!(right_edge.left.width(), px(MIDDLE_HEIGHT, 1.25));
        assert_eq!(right_edge.right.width(), px(MIDDLE_HEIGHT, 1.25));
        assert_eq!(right_edge.left.height(), px(120.0, 1.25));
        assert_eq!(right_edge.right.height(), px(120.0, 1.25));
        assert!(right_edge.left.bottom + px(MIN_GAP, 0.75) <= right_edge.middle.top);
        assert!(right_edge.middle.bottom + px(MIN_GAP, 0.75) <= right_edge.right.top);
        // smaller side islands are narrower columns, at their own size, still against the edge
        let right_smaller_sides = islands_sized_on_edge(work, 1.25, 0.75, Widths { left: 120.0, middle: 400.0, right: 120.0 }, true, DockEdge::Right, false, None);
        assert_eq!(right_smaller_sides.left.width(), px(MIDDLE_HEIGHT, 0.75));
        assert_eq!(right_smaller_sides.right.width(), px(MIDDLE_HEIGHT, 0.75));
        assert_eq!(right_smaller_sides.left.right, right_smaller_sides.middle.right);
        // secondary monitor (offset, narrower): side islands scale independently and never overlap the middle
        let secondary = Rect::new(1920, 0, 1920 + 1366, 768);
        let sec = islands_sized(secondary, 0.85, 1.25, Widths { left: 260.0, middle: 500.0, right: 120.0 }, false);
        assert!(sec.left.left >= secondary.left && sec.right.right <= secondary.right);
        assert!(sec.left.right + px(MIN_GAP, 0.85) <= sec.middle.left);
        assert!(sec.middle.right + px(MIN_GAP, 0.85) <= sec.right.left);
    }
}
