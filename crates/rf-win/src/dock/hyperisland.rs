//! HyperIsland's rules: which activity the Dock's middle island shows above its icons, for how long, and in which form. Pure: the
//! time is an argument, so the rules are the same on any machine and in tests. Design: notes/design/2026-12-13-hyperisland.md.
//!
//! * AN ACTIVITY is something that happened (the volume changed, a headset connected...). One of each kind is kept: a new one of a
//!   kind already there replaces it and starts its time again, so a volume key held down is ONE alert that follows the level and ends
//!   a moment after the last change, never a stack of alerts.
//! * THE FORMS follow Apple's Dynamic Island: the newest activity in the compact place, the one before it as a small circle beside it
//!   (never more than two on screen; a double click brings the others round), and the expanded form on the user's click, which stays
//!   until it is put back (the times start again then, so nothing vanishes the moment it is let go).
//! * THE TIMES (design, "My calls"): volume and brightness 1.5 s after the last change, the other phase-1 alerts 3 s.

pub mod notice;
pub mod pipe;

/// Something HyperIsland shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Activity {
    /// The output volume, 0.0 to 1.0.
    Volume { level: f32, muted: bool },
    /// The screen's brightness, 0.0 to 1.0.
    Brightness { level: f32 },
    /// A Bluetooth headset connected (its battery when it reports one).
    Headset { name: String, battery: Option<u8> },
    /// The charger was plugged or unplugged, or the battery is low.
    Power { plugged: bool, charging: bool, percent: Option<u8>, low: bool },
    /// The keyboard language changed: its short code (TR, EN...).
    Language { code: String },
    /// A drive may be pulled out now.
    SafeToRemove { letter: char, label: String },
    /// The music changed: a new track, or it was paused or played again (any program with a Windows media session: Spotify, a
    /// browser, the Media Player).
    Music { title: String, artist: String, app: String, playing: bool },
    /// A file operation of the Status Center (a copy, a move, a delete, an extraction, a HyperDownload download) that has run for a
    /// moment: its title, how far it is (0 to 1, when its engine counts), and whether it runs, ended or failed.
    Transfer { title: String, fraction: Option<f32>, state: TransferState },
    /// A lock key was pressed: whether its lock is on now.
    LockKey { key: LockKey, on: bool },
    /// All add-ons share one place, so a burst never fills the island.
    AddOn(notice::Notice),
}

/// The keys that lock something. (Insert has none: Windows keeps no overwrite state of its own, each program has its own.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockKey {
    Caps,
    Num,
    Scroll,
}

impl LockKey {
    /// The key of a virtual-key code (VK_CAPITAL, VK_NUMLOCK, VK_SCROLL).
    pub fn of(vk: u16) -> Option<LockKey> {
        match vk {
            0x14 => Some(LockKey::Caps),
            0x90 => Some(LockKey::Num),
            0x91 => Some(LockKey::Scroll),
            _ => None,
        }
    }

    /// The name printed on the key, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            LockKey::Caps => "Caps Lock",
            LockKey::Num => "Num Lock",
            LockKey::Scroll => "Scroll Lock",
        }
    }
}

/// Where a [`Activity::Transfer`] stands.
#[derive(Debug, Clone, PartialEq)]
pub enum TransferState {
    Running,
    Done,
    /// It failed: the reason.
    Failed(String),
}

/// The kind of an activity: one of each kind is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Volume,
    Brightness,
    Headset,
    Power,
    Language,
    SafeToRemove,
    Music,
    Transfer,
    LockKey,
    AddOn,
}

impl Activity {
    pub fn kind(&self) -> Kind {
        match self {
            Activity::Volume { .. } => Kind::Volume,
            Activity::Brightness { .. } => Kind::Brightness,
            Activity::Headset { .. } => Kind::Headset,
            Activity::Power { .. } => Kind::Power,
            Activity::Language { .. } => Kind::Language,
            Activity::SafeToRemove { .. } => Kind::SafeToRemove,
            Activity::Music { .. } => Kind::Music,
            Activity::Transfer { .. } => Kind::Transfer,
            Activity::LockKey { .. } => Kind::LockKey,
            Activity::AddOn(_) => Kind::AddOn,
        }
    }

    fn lifetime(&self) -> u64 {
        match self {
            Activity::AddOn(n) => n.ms,
            _ => duration_ms(self.kind()),
        }
    }
}

/// How long an activity of `kind` stays after it last changed, in ms.
pub fn duration_ms(kind: Kind) -> u64 {
    match kind {
        Kind::Volume | Kind::Brightness | Kind::LockKey => 1500,
        Kind::Headset | Kind::Power | Kind::Language | Kind::SafeToRemove | Kind::Music => 3000,
        // (a running operation is updated about once a second, each time with its time again: it stays while it runs)
        Kind::Transfer => 3000,
        Kind::AddOn => 4000,
    }
}

/// What is on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Hidden,
    /// One activity.
    Compact,
    /// One activity and, beside it, the circle of the one before it.
    CompactAndMinimal,
    /// The compact one opened on the user's click.
    Expanded,
}

/// The longest an add-on notice waits for a pointer resting on it. The island never takes the focus, and a pointer that left it
/// quickly could leave no "pointer out" behind: the notice then stood for ever (the owner, 2026-12-23, a hypersnip "Copied" notice).
pub const MAX_HOVER_MS: u64 = 30_000;

/// The activities and the form. Newest first.
#[derive(Debug, Clone, Default)]
pub struct Island {
    live: Vec<(Activity, u64)>,
    expanded: bool,
    notice_hovered: bool,
    /// When the pointer came onto the add-on notice (`notice_hovered`), for `MAX_HOVER_MS`.
    hover_since: u64,
    /// The user closed it with a double click: the activities stay (and their times run), nothing shows until the next double click
    /// or the next news.
    closed: bool,
    /// How many double clicks have brought the next activity round since the last news: after the last one comes "closed".
    turns: usize,
}

impl Island {
    pub fn new() -> Island {
        Island::default()
    }

    /// `a` happened at `now_ms`: it takes the compact place (replacing one of its kind) and its time starts again.
    pub fn push(&mut self, a: Activity, now_ms: u64) {
        self.hover_notice(false, now_ms);
        let kind = a.kind();
        self.live.retain(|(x, _)| x.kind() != kind);
        let until = now_ms + a.lifetime();
        self.live.insert(0, (a, until));
        self.closed = false;
        self.turns = 0;
    }

    /// `a` goes on (a running operation's progress): it takes the place of its kind where that is, with its time again, without coming
    /// to the front or opening an island the user closed; an activity of a kind not there yet is news, as [`Island::push`].
    pub fn update(&mut self, a: Activity, now_ms: u64) {
        let kind = a.kind();
        let until = now_ms + a.lifetime();
        match self.live.iter_mut().find(|(x, _)| x.kind() == kind) {
            Some(slot) => *slot = (a, until),
            None => self.push(a, now_ms),
        }
    }

    /// What a live activity says has changed with nothing new to announce (the music paused from the island's own button, say): it
    /// is replaced where it is, keeping its time. Nothing is added, brought to the front or opened. True when something changed.
    pub fn refresh(&mut self, a: Activity) -> bool {
        let kind = a.kind();
        match self.live.iter_mut().find(|(x, _)| x.kind() == kind) {
            Some(slot) if slot.0 != a => {
                slot.0 = a;
                true
            }
            _ => false,
        }
    }

    /// The checks can finish in either order, even while another activity is in front.
    pub fn add_notice_action(&mut self, index: usize, action: notice::Action) -> bool {
        for (a, _) in &mut self.live {
            if let Activity::AddOn(n) = a {
                n.actions.insert(index.min(n.actions.len()), action);
                return true;
            }
        }
        false
    }

    /// Only the notice under the pointer gets more time. Other activities keep their deadlines.
    pub fn hover_notice(&mut self, over: bool, now_ms: u64) {
        if over == self.notice_hovered || self.closed {
            return;
        }
        if let Some((Activity::AddOn(n), until)) = self.live.first_mut() && n.v == 2 {
            self.notice_hovered = over;
            if over {
                self.hover_since = now_ms;
            } else {
                *until = now_ms + n.ms;
            }
        }
    }

    pub fn dismiss_notice(&mut self, now_ms: u64) {
        if !self.closed && matches!(self.compact(), Some(Activity::AddOn(_))) {
            self.collapse(now_ms);
            self.live.remove(0);
            self.notice_hovered = false;
            self.turns = 0;
        }
    }

    /// Lets the times run to `now_ms`: what is over goes. True when something went. Nothing goes while expanded.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.expanded {
            return false;
        }
        // (a pointer that left without the window hearing of it must not hold the notice for ever)
        if self.notice_hovered && now_ms >= self.hover_since.saturating_add(MAX_HOVER_MS) {
            self.hover_notice(false, now_ms);
        }
        let before = self.live.len();
        self.live.retain(|(a, until)| *until > now_ms || (self.notice_hovered && matches!(a, Activity::AddOn(_))));
        if self.live.is_empty() {
            self.closed = false;
            self.turns = 0;
        }
        self.live.len() != before
    }

    /// Something is there, shown or closed by the user (a double click on the middle island then belongs to HyperIsland).
    pub fn has_live(&self) -> bool {
        !self.live.is_empty()
    }

    pub fn form(&self) -> Form {
        match (self.live.len(), self.expanded) {
            (0, _) => Form::Hidden,
            _ if self.closed => Form::Hidden,
            (_, true) => Form::Expanded,
            (1, false) => Form::Compact,
            _ => Form::CompactAndMinimal,
        }
    }

    pub fn compact(&self) -> Option<&Activity> {
        self.live.first().map(|(a, _)| a)
    }

    pub fn minimal(&self) -> Option<&Activity> {
        if self.expanded { None } else { self.live.get(1).map(|(a, _)| a) }
    }

    /// The double click goes round: each activity in turn takes the compact place (with its full time), and after the last one the
    /// island is closed; the next double click opens it again from the newest (user, 2026-12-13: "music open, a double click closes
    /// it, another opens it; with more open, it goes between them, closed included").
    pub fn cycle(&mut self, now_ms: u64) {
        if self.live.is_empty() {
            return;
        }
        self.hover_notice(false, now_ms);
        self.expanded = false;
        if self.closed {
            self.closed = false;
            self.turns = 0;
        } else if self.turns + 1 >= self.live.len() {
            // (back to the order it had before the turns: the newest first, as it opens again)
            let back = self.turns % self.live.len();
            self.live.rotate_right(back);
            self.closed = true;
            self.turns = 0;
            return;
        } else {
            self.live.rotate_left(1);
            self.turns += 1;
        }
        self.live[0].1 = self.live[0].1.max(now_ms + self.live[0].0.lifetime());
    }

    /// The user's click: the compact activity opens and nothing times out until [`Island::collapse`].
    pub fn expand(&mut self) {
        if !self.live.is_empty() {
            self.expanded = true;
        }
    }

    /// Put back (Escape, a click elsewhere): every activity gets its full time from `now_ms`.
    pub fn collapse(&mut self, now_ms: u64) {
        if !self.expanded {
            return;
        }
        self.expanded = false;
        for (a, until) in &mut self.live {
            *until = now_ms + a.lifetime();
        }
    }

    /// When the next activity is over (`None`: nothing will change by itself: empty, or expanded).
    pub fn next_deadline(&self) -> Option<u64> {
        if self.expanded {
            return None;
        }
        let held = self.notice_hovered.then(|| self.hover_since.saturating_add(MAX_HOVER_MS));
        self.live.iter().skip(usize::from(self.notice_hovered)).map(|(_, until)| *until).chain(held).min()
    }

    /// The pointer stands on an add-on notice, which waits for it.
    pub fn notice_hovered(&self) -> bool {
        self.notice_hovered
    }

    /// Everything goes at once (the switch turned off, the Dock closing).
    pub fn clear(&mut self) {
        self.live.clear();
        self.notice_hovered = false;
        self.expanded = false;
        self.closed = false;
        self.turns = 0;
    }
}

// ---------------------------------------------------------------- sizes

use super::layout::{DockEdge, Rect};

/// The compact island's height, logical px (times the Dock's unit).
pub const COMPACT_H: f32 = 36.0;
/// The minimal circle's diameter.
pub const MINIMAL_D: f32 = 36.0;
/// The room between the middle island and HyperIsland, and between the compact island and its circle.
pub const GAP: f32 = 8.0;
/// The expanded form's width.
pub const EXPANDED_W: f32 = 360.0;
/// How far above the monitor's bottom edge the full-screen form stands (no Dock under it then).
pub const FULL_SCREEN_LIFT: f32 = 24.0;

/// The compact width of an activity of `kind` when nothing else is known: a level bar needs room, a language code little.
pub fn compact_width(kind: Kind) -> f32 {
    match kind {
        Kind::Volume | Kind::Brightness => 220.0,
        Kind::Language => 96.0,
        Kind::Headset | Kind::Power | Kind::SafeToRemove => 240.0,
        Kind::Music => 320.0,
        Kind::Transfer | Kind::AddOn => 300.0,
        Kind::LockKey => 180.0,
    }
}

/// The narrowest and the widest compact island (logical px): never a sliver, never wider than a glance takes in.
pub const MIN_W: f32 = 96.0;
pub const MAX_W: f32 = 380.0;

/// The compact width of `a`, from what it says: the symbol's plate and the padding, the words at about 7.5 px a letter (the
/// island's 13 px semibold), the level bar for the volume and the brightness. The island grows to its content, as the iPhone's does.
pub fn content_width(a: &Activity) -> f32 {
    let letters = |s: &str| s.chars().count() as f32;
    // plate (24) + gaps and padding (8 + 10 + 16)
    let chrome = 58.0;
    let w = match a {
        Activity::Volume { .. } | Activity::Brightness { .. } | Activity::LockKey { .. } => compact_width(a.kind()),
        Activity::Language { code } => chrome + letters(code) * 9.0,
        Activity::Headset { name, battery } => chrome + letters(name) * 7.5 + battery.map_or(0.0, |_| 44.0),
        Activity::Power { percent, low, plugged, .. } => chrome + if *plugged || *low { 92.0 } else { 46.0 } + percent.map_or(0.0, |_| 40.0),
        Activity::SafeToRemove { label, .. } => chrome + 90.0 + letters(label) * 6.5,
        Activity::Music { title, artist, .. } => chrome + letters(title) * 7.5 + letters(artist) * 6.5 + 24.0,
        Activity::AddOn(n) => chrome + (letters(&n.title) * 7.5).max(letters(&n.app) * 6.5 + n.subtitle.as_deref().map_or(0.0, |s| 10.0 + letters(s) * 6.5)),
        // (running: the title, at most about 22 letters of it, then a level bar and the percent)
        Activity::Transfer { title, state: TransferState::Running, .. } => chrome + letters(title).min(22.0) * 7.5 + 130.0,
        Activity::Transfer { title, state: TransferState::Done, .. } => chrome + 44.0 + letters(title) * 6.5,
        Activity::Transfer { title, state: TransferState::Failed(why), .. } => chrome + letters(title) * 7.5 + letters(why) * 6.5,
    };
    w.clamp(MIN_W, MAX_W)
}

/// The expanded form's height for `kind`.
pub fn expanded_height(kind: Kind) -> f32 {
    match kind {
        Kind::Volume | Kind::Brightness | Kind::LockKey => 96.0,
        Kind::Headset | Kind::Power | Kind::Language | Kind::SafeToRemove => 120.0,
        // (the words, the track's bar and the buttons)
        Kind::Music => 160.0,
        Kind::Transfer | Kind::AddOn => 120.0,
    }
}

/// The capsule's corner radius at height `h`: a full capsule, except that the tall music form keeps less, or a long title and the
/// times beside the bar would be cut off by the corners.
pub fn corner_radius(kind: Kind, h: f32) -> f32 {
    let full = h / 2.0;
    if kind == Kind::Music { full.min(44.0) } else { full }
}

/// Where HyperIsland stands in `form`, device px. In the Dock `anchor` is the middle island's glass rectangle and the island stands
/// centred above it with [`GAP`] between them, so the icons are never under it; in full screen `anchor` is the monitor and the island
/// stands centred [`FULL_SCREEN_LIFT`] above its bottom edge. `Hidden` is the compact rectangle squeezed to no height on the same
/// bottom edge: the spring grows the island out of the middle island's top from there.
pub fn rect_for(form: Form, kind: Option<Kind>, anchor: Rect, unit: f32, full_screen: bool) -> Rect {
    let kind = kind.unwrap_or(Kind::Volume);
    rect_sized(form, kind, compact_width(kind), anchor, unit, full_screen)
}

/// [`rect_for`] with the compact width given (from [`content_width`]).
pub fn rect_sized(form: Form, kind: Kind, compact_w: f32, anchor: Rect, unit: f32, full_screen: bool) -> Rect {
    let px = |v: f32| (v * unit).round() as i32;
    let bottom = if full_screen { anchor.bottom - px(FULL_SCREEN_LIFT) } else { anchor.top - px(GAP) };
    let (w, h) = match form {
        Form::Hidden => (px(compact_w), 0),
        Form::Compact => (px(compact_w), px(COMPACT_H)),
        Form::CompactAndMinimal => (px(compact_w) + px(GAP) + px(MINIMAL_D), px(COMPACT_H)),
        Form::Expanded => (px(EXPANDED_W), px(expanded_height(kind))),
    };
    let centre = (anchor.left + anchor.right) / 2;
    let left = centre - w / 2;
    Rect::new(left, bottom - h, left + w, bottom)
}

/// Where a capsule (or the window it moves in) of `size` device px stands beside the middle island of a dock that is not at the bottom:
/// on the island's side facing the desktop, centred on it, inside the `work` area. Risen from the glass's top as on the bottom edge it
/// was off the screen on a top dock, and hung over the screen's side on a vertical one.
pub fn beside_dock(anchor: Rect, work: Rect, edge: DockEdge, unit: f32, (w, h): (i32, i32)) -> Rect {
    let gap = (GAP * unit).round() as i32;
    let (w, h) = (w.min(work.width().max(1)), h.min(work.height().max(1)));
    let (x, y) = (anchor.left + (anchor.width() - w) / 2, anchor.top + (anchor.height() - h) / 2);
    let (x, y) = match edge {
        DockEdge::Bottom => (x, anchor.top - gap - h),
        DockEdge::Top => (x, anchor.bottom + gap),
        DockEdge::Right => (anchor.left - gap - w, y),
        DockEdge::Left => (anchor.right + gap, y),
    };
    Rect::from_xywh(x.clamp(work.left, (work.right - w).max(work.left)), y.clamp(work.top, (work.bottom - h).max(work.top)), w, h)
}

/// The monitor HyperIsland shows on: the one that holds the centre of the window in front (the user is looking there), else the
/// primary one. `monitors` are the monitors that have a Dock. Pure.
pub fn target_monitor(front: Option<Rect>, monitors: &[Rect], primary: Rect) -> Rect {
    let Some(f) = front else { return primary };
    let (x, y) = ((f.left + f.right) / 2, (f.top + f.bottom) / 2);
    monitors.iter().copied().find(|m| x >= m.left && x < m.right && y >= m.top && y < m.bottom).unwrap_or(primary)
}

/// Whether an incoming activity should be skipped in full screen (issue 4747): with the switch on,
/// song-change alerts stay away from full-screen programs (borderless included) while other alerts
/// still show as before.
pub fn suppress_in_fullscreen(kind: Kind, full_screen: bool, hide_music_fullscreen: bool) -> bool {
    full_screen && hide_music_fullscreen && kind == Kind::Music
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copying(pct: f32) -> Activity {
        Activity::Transfer { title: "Copying 3 items".into(), fraction: Some(pct), state: TransferState::Running }
    }

    #[test]
    fn beside_every_edge_the_capsule_is_on_the_screen_and_inside_its_window() {
        for (edge, glass, work) in [
            (DockEdge::Top, Rect::new(660, 4, 1260, 76), Rect::new(0, 80, 1920, 1080)),
            (DockEdge::Left, Rect::new(4, 240, 76, 840), Rect::new(80, 0, 1920, 1080)),
            (DockEdge::Right, Rect::new(1844, 240, 1916, 840), Rect::new(0, 0, 1840, 1080)),
        ] {
            let frame = beside_dock(glass, work, edge, 1.0, (648, 480));
            let capsule = beside_dock(glass, work, edge, 1.0, (220, 36));
            assert!(work.covers(&frame), "{edge:?}: {frame:?}");
            assert!(frame.covers(&capsule), "{edge:?}: {capsule:?} in {frame:?}");
            let gap = match edge {
                DockEdge::Top => capsule.top - glass.bottom,
                DockEdge::Left => capsule.left - glass.right,
                _ => glass.left - capsule.right,
            };
            assert_eq!(gap, GAP as i32, "{edge:?}");
        }
    }

    #[test]
    fn a_running_operation_goes_on_in_its_place_without_taking_the_front() {
        let mut i = Island::new();
        i.update(copying(0.1), 0);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Transfer), "the first one is news");
        i.push(Activity::Volume { level: 0.5, muted: false }, 100);
        i.update(copying(0.2), 200);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Volume), "the volume alert keeps the front");
        assert_eq!(i.minimal(), Some(&copying(0.2)));
        // its time starts again with each update: still there long after the first one's 3 s
        for t in (1000..=9000).step_by(1000) {
            i.update(copying(t as f32 / 10_000.0), t);
            i.tick(t);
        }
        assert!(i.live.iter().any(|(a, _)| a.kind() == Kind::Transfer));
    }

    #[test]
    fn an_update_does_not_open_an_island_the_user_closed() {
        let mut i = Island::new();
        i.update(copying(0.1), 0);
        i.cycle(10);
        assert_eq!(i.form(), Form::Hidden);
        i.update(copying(0.5), 1000);
        assert_eq!(i.form(), Form::Hidden);
        i.push(Activity::Transfer { title: "Copying 3 items".into(), fraction: None, state: TransferState::Done }, 2000);
        assert_eq!(i.form(), Form::Compact, "the end is news");
    }

    #[test]
    fn a_running_operation_s_width_does_not_grow_with_a_long_title() {
        let short = content_width(&Activity::Transfer { title: "x".repeat(22), fraction: Some(0.5), state: TransferState::Running });
        let long = content_width(&Activity::Transfer { title: "x".repeat(200), fraction: Some(0.5), state: TransferState::Running });
        assert_eq!(short, long);
        assert!(long <= MAX_W);
    }

    #[test]
    fn a_refresh_changes_what_is_there_and_nothing_else() {
        let song = |playing| Activity::Music { title: "Song".into(), artist: "Band".into(), app: "Spotify".into(), playing };
        let mut i = Island::new();
        assert!(!i.refresh(song(true)), "nothing is added");
        assert_eq!(i.form(), Form::Hidden);
        i.push(song(true), 0);
        i.push(Activity::Volume { level: 0.5, muted: false }, 100);
        assert!(i.refresh(song(false)));
        assert!(!i.refresh(song(false)), "the same again");
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Volume), "not brought to the front");
        assert_eq!(i.minimal(), Some(&song(false)));
        assert_eq!(i.next_deadline(), Some(1600), "the times stand");
        i.cycle(200);
        i.cycle(210);
        assert_eq!(i.form(), Form::Hidden);
        assert!(i.refresh(song(true)));
        assert_eq!(i.form(), Form::Hidden, "a closed island stays closed");
    }

    #[test]
    fn the_three_lock_keys_and_no_other() {
        assert_eq!([0x14, 0x90, 0x91].map(LockKey::of), [Some(LockKey::Caps), Some(LockKey::Num), Some(LockKey::Scroll)]);
        assert_eq!(LockKey::of(0x2D), None, "Insert has no state to show");
        let a = Activity::LockKey { key: LockKey::Caps, on: true };
        assert_eq!((a.kind(), content_width(&a), duration_ms(a.kind())), (Kind::LockKey, 180.0, 1500));
    }

    #[test]
    fn a_volume_alert_lasts_a_second_and_a_half_after_the_last_change() {
        let mut i = Island::new();
        i.push(Activity::Volume { level: 0.5, muted: false }, 0);
        i.push(Activity::Volume { level: 0.6, muted: false }, 1000);
        assert!(!i.tick(2400));
        assert_eq!(i.form(), Form::Compact);
        assert!(i.tick(2500));
        assert_eq!(i.form(), Form::Hidden);
    }

    #[test]
    fn the_newer_kind_takes_the_compact_place_and_the_older_becomes_minimal() {
        let mut i = Island::new();
        i.push(Activity::Power { plugged: true, charging: true, percent: Some(40), low: false }, 0);
        i.push(Activity::Volume { level: 0.3, muted: false }, 100);
        assert_eq!(i.form(), Form::CompactAndMinimal);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Volume));
        assert_eq!(i.minimal().map(Activity::kind), Some(Kind::Power));
        i.tick(1600);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Power));
        assert_eq!(i.form(), Form::Compact);
    }

    #[test]
    fn never_more_than_two_on_screen_and_cycle_brings_the_others() {
        let mut i = Island::new();
        i.push(Activity::Language { code: "TR".into() }, 0);
        i.push(Activity::Power { plugged: false, charging: false, percent: Some(80), low: false }, 10);
        i.push(Activity::Volume { level: 0.2, muted: false }, 20);
        assert_eq!(i.form(), Form::CompactAndMinimal);
        i.cycle(30);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Power));
    }

    #[test]
    fn an_expanded_island_does_not_time_out_until_collapsed() {
        let mut i = Island::new();
        i.push(Activity::Brightness { level: 0.7 }, 0);
        i.expand();
        assert!(!i.tick(10_000));
        assert_eq!(i.form(), Form::Expanded);
        i.collapse(10_000);
        i.tick(10_000 + 1500);
        assert_eq!(i.form(), Form::Hidden);
    }

    #[test]
    fn a_double_click_goes_round_the_activities_and_closed() {
        let mut i = Island::new();
        i.push(Activity::Language { code: "TR".into() }, 0);
        i.push(Activity::Volume { level: 0.2, muted: false }, 10);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Volume));
        i.cycle(20);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Language));
        i.cycle(30);
        assert_eq!(i.form(), Form::Hidden, "after the last one: closed");
        assert!(i.has_live(), "closed by the user, the activities are still there");
        i.cycle(40);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Volume), "and round again");
    }

    #[test]
    fn one_activity_closes_and_opens_on_a_double_click_and_news_opens_it() {
        let mut i = Island::new();
        i.push(Activity::Headset { name: "Buds".into(), battery: None }, 0);
        i.cycle(10);
        assert_eq!(i.form(), Form::Hidden);
        i.cycle(20);
        assert_eq!(i.form(), Form::Compact);
        i.cycle(30);
        i.push(Activity::Volume { level: 0.5, muted: false }, 40);
        assert_eq!(i.form(), Form::CompactAndMinimal, "new news opens a closed island");
    }

    #[test]
    fn the_island_follows_the_monitor_of_the_window_in_front() {
        let (a, b) = (Rect::new(0, 0, 2560, 1440), Rect::new(2560, -400, 4480, 680));
        assert_eq!(target_monitor(Some(Rect::new(2700, -300, 3800, 500)), &[a, b], a), b);
        assert_eq!(target_monitor(Some(Rect::new(100, 100, 900, 700)), &[a, b], a), a);
        assert_eq!(target_monitor(None, &[a, b], a), a);
        assert_eq!(target_monitor(Some(Rect::new(9000, 0, 9100, 100)), &[a, b], a), a, "off every monitor: the primary");
    }

    #[test]
    fn a_new_track_shows_for_three_seconds() {
        let mut i = Island::new();
        i.push(Activity::Music { title: "Song".into(), artist: "Band".into(), app: "Spotify".into(), playing: true }, 0);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Music));
        assert!(!i.tick(2999));
        assert!(i.tick(3000));
        assert_eq!(compact_width(Kind::Music), 320.0);
    }

    #[test]
    fn the_island_is_as_wide_as_what_it_says() {
        let short = content_width(&Activity::Language { code: "TR".into() });
        let long = content_width(&Activity::Music { title: "A rather long song title".into(), artist: "Some Band".into(), app: "Spotify".into(), playing: true });
        assert_eq!(short, MIN_W, "a language code: the narrowest island");
        assert!(long > 300.0 && long <= MAX_W, "{long}");
        let huge = content_width(&Activity::Music { title: "x".repeat(200), artist: String::new(), app: String::new(), playing: true });
        assert_eq!(huge, MAX_W, "never wider than the widest");
        assert_eq!(content_width(&Activity::Volume { level: 0.5, muted: false }), 220.0);
    }

    #[test]
    fn only_the_tall_music_form_has_less_than_a_full_capsules_corners() {
        assert_eq!(corner_radius(Kind::Music, COMPACT_H), 18.0);
        assert_eq!(corner_radius(Kind::Music, expanded_height(Kind::Music)), 44.0);
        assert_eq!(corner_radius(Kind::Headset, expanded_height(Kind::Headset)), 60.0);
    }

    #[test]
    fn nothing_left_means_no_deadline() {
        assert_eq!(Island::new().next_deadline(), None);
    }

    #[test]
    fn the_compact_island_stands_centred_above_the_middle_island_and_never_overlaps_it() {
        let mid = Rect::new(800, 1350, 1760, 1430);
        let r = rect_for(Form::Compact, Some(Kind::Volume), mid, 1.0, false);
        assert_eq!(r.bottom, mid.top - 8);
        assert_eq!((r.left + r.right) / 2, (mid.left + mid.right) / 2);
        assert_eq!(r.width(), 220);
        assert_eq!(r.height(), 36);
    }

    #[test]
    fn in_full_screen_it_stands_at_the_bottom_centre_of_the_monitor() {
        let mon = Rect::new(0, 0, 2560, 1440);
        let r = rect_for(Form::Compact, Some(Kind::Brightness), mon, 1.25, true);
        assert_eq!(r.bottom, 1440 - 30);
        assert_eq!((r.left + r.right) / 2, 1280);
    }

    #[test]
    fn hidden_is_a_zero_height_strip_where_the_compact_island_stands() {
        let mid = Rect::new(800, 1350, 1760, 1430);
        let h = rect_for(Form::Hidden, Some(Kind::Volume), mid, 1.0, false);
        assert_eq!(h.height(), 0);
        assert_eq!(h.bottom, mid.top - 8);
    }

    #[test]
    fn the_minimal_circle_widens_the_island_to_the_right() {
        let mid = Rect::new(800, 1350, 1760, 1430);
        let a = rect_for(Form::Compact, Some(Kind::Volume), mid, 1.0, false);
        let b = rect_for(Form::CompactAndMinimal, Some(Kind::Volume), mid, 1.0, false);
        assert_eq!(b.width(), a.width() + 8 + 36);
    }

    #[test]
    fn music_alerts_can_be_suppressed_in_full_screen_without_hiding_other_alerts() {
        assert!(suppress_in_fullscreen(Kind::Music, true, true));
        assert!(!suppress_in_fullscreen(Kind::Music, false, true));
        assert!(!suppress_in_fullscreen(Kind::Music, true, false));
        for kind in [
            Kind::Volume,
            Kind::Brightness,
            Kind::Headset,
            Kind::Power,
            Kind::Language,
            Kind::SafeToRemove,
            Kind::Transfer,
            Kind::LockKey,
            Kind::AddOn,
        ] {
            assert!(!suppress_in_fullscreen(kind, true, true), "{kind:?} still shows in full screen");
        }
    }
}
