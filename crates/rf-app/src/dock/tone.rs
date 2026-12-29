//! Light or dark foreground for one island, chosen from how bright the picture behind its glass is.
//!
//! The islands follow the system's theme: light text on a dark glass. Over a white page the glass is light grey and light text can
//! hardly be read. So each island looks at the brightness of what is BEHIND its glass (`rf_win::glass::backdrop_luma`, 0 to 1) and
//! turns its foreground and its glass tint the other way when the page behind is bright: dark glass with light text, or light glass
//! with dark text. Two docks that were read for ideas do the same (the value, not the thresholds, is theirs).
//!
//! Hysteresis keeps the island from flickering when the brightness sits near the line: it switches to dark text only above
//! [`TO_DARK_TEXT_ABOVE`] and back to light text only below [`TO_LIGHT_TEXT_BELOW`]; between the two it stays as it is. The change of
//! the foreground is eased over [`EASE_MS`]. Another picture that comes to rest between the two lines (from a white window to a light
//! blue wallpaper) is not near the line by chance: there the system's theme decides ([`NEW_PICTURE`]). Everything here is pure: the brightness and the time are arguments.
//!
//! THE ISLANDS OF ONE DOCK SHARE THE BAND BETWEEN THE LINES (issue 4994, [`shared_tones`]): over one page of middling brightness each
//! kept what its own history had left it in, so one was light and the next dark. An island well inside the band goes with the others;
//! outside it each still decides for itself, since a white and a dark window can lie behind two islands of one dock.
//!
//! WHEN THE GLASS IS NOT RUNNING there is no brightness to go by: the island paints its own fill and the system's theme decides, as
//! it did before. The same when the engine has not measured yet, and it is where the island starts from.

/// The backdrop has to be brighter than this for light glass with dark text to replace dark glass with light text.
pub const TO_DARK_TEXT_ABOVE: f32 = 0.58;
/// ... and darker than this for the dark glass to come back.
pub const TO_LIGHT_TEXT_BELOW: f32 = 0.46;
/// How far the brightness has to be from the one the island last went by for what is behind it to count as another picture.
pub const NEW_PICTURE: f32 = 0.15;
/// Two looks this close to each other: the picture has come to rest (a window that is fading or a video is passed over).
pub const AT_REST: f32 = 0.02;
/// How long the foreground takes to change.
pub const EASE_MS: u64 = 300;

/// The hysteresis alone: whether the island wants the light glass (dark text) after seeing `luma`, given what it wants now.
pub fn wants_light_glass(now_light: bool, luma: f32) -> bool {
    if now_light {
        // stays light until the page is clearly dark again (`Tone::feed` never passes a value that is not a number)
        luma >= TO_LIGHT_TEXT_BELOW
    } else {
        luma > TO_DARK_TEXT_ABOVE
    }
}

/// How far inside the band an island has to be to go with the others. Nearer to a line it keeps its tone, so one whose backdrop
/// trembles on that line does not turn at every look: its own way on one side, the others' on the other.
pub const FOLLOW_MARGIN: f32 = 0.02;

/// The tones the measured islands of one dock take, `true` being the light glass, from what each has now and the brightness behind it.
/// An island well inside the band takes the tone of those that are not, when these agree, and keeps its own when they do not. When
/// all are inside and differ, the mean of their brightness picks one tone for all. Pure.
pub fn shared_tones(islands: &[(bool, f32)]) -> Vec<bool> {
    let follows = |luma: f32| luma > TO_LIGHT_TEXT_BELOW + FOLLOW_MARGIN && luma < TO_DARK_TEXT_ABOVE - FOLLOW_MARGIN;
    let own: Vec<bool> = islands.iter().map(|&(light, luma)| wants_light_glass(light, luma)).collect();
    let leaders: Vec<bool> = islands.iter().zip(&own).filter(|((_, luma), _)| !follows(*luma)).map(|(_, &light)| light).collect();
    let agreed = |tones: &[bool]| tones.first().copied().filter(|t| tones.iter().all(|x| x == t));
    let tone = if leaders.is_empty() {
        let mean = islands.iter().map(|(_, luma)| luma).sum::<f32>() / islands.len().max(1) as f32;
        Some(agreed(&own).unwrap_or(mean > (TO_LIGHT_TEXT_BELOW + TO_DARK_TEXT_ABOVE) / 2.0))
    } else {
        agreed(&leaders)
    };
    islands.iter().zip(own).map(|(&(_, luma), own)| if follows(luma) { tone.unwrap_or(own) } else { own }).collect()
}

/// The easing curve of a change: 0 to 1 over [`EASE_MS`], slow at both ends.
pub fn ease(elapsed_ms: u64) -> f32 {
    let t = (elapsed_ms as f32 / EASE_MS as f32).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    /// The system is in the dark theme.
    system_dark: bool,
    /// The island wants the light glass with dark text (the target of the easing).
    light: bool,
    /// Where the easing started, and where it goes, as a mix: 0 is the dark glass with light text, 1 the light glass with dark text.
    from: f32,
    to: f32,
    since_ms: u64,
    /// The brightness the island last went by, and the one of the last look.
    went_by: Option<f32>,
    last: Option<f32>,
}

impl Tone {
    /// An island that has not looked at anything yet: the system's theme, at rest.
    pub fn new(system_dark: bool) -> Tone {
        let to = if system_dark { 0.0 } else { 1.0 };
        Tone { system_dark, light: !system_dark, from: to, to, since_ms: 0, went_by: None, last: None }
    }

    /// The glass tint the engine is asked for: dark glass goes with light text.
    pub fn glass_dark(&self) -> bool {
        !self.light
    }

    /// The target as a flag: true is light glass with dark text.
    #[cfg(test)]
    pub fn wants_light(&self) -> bool {
        self.light
    }

    /// 0 (dark glass, light text) to 1 (light glass, dark text) at `now_ms`, with the change eased.
    pub fn mix(&self, now_ms: u64) -> f32 {
        if self.from == self.to {
            return self.to;
        }
        self.from + (self.to - self.from) * ease(now_ms.saturating_sub(self.since_ms))
    }

    /// Whether nothing is moving at `now_ms` (the island needs no more frames for the foreground).
    pub fn settled(&self, now_ms: u64) -> bool {
        self.from == self.to || now_ms.saturating_sub(self.since_ms) >= EASE_MS
    }

    fn retarget(&mut self, light: bool, now_ms: u64) {
        if light == self.light {
            return;
        }
        // from wherever the mix is now, so a change that arrives while another is under way does not jump
        self.from = self.mix(now_ms);
        self.to = if light { 1.0 } else { 0.0 };
        self.since_ms = now_ms;
        self.light = light;
    }

    /// The system's theme changed. While the island goes by the system (no brightness known) this changes what it wants; otherwise the
    /// backdrop decides and only the starting point of a later fallback changes. True when the target changed.
    pub fn set_system(&mut self, dark: bool, backdrop_known: bool, now_ms: u64) -> bool {
        self.system_dark = dark;
        if backdrop_known {
            return false;
        }
        let before = self.light;
        self.retarget(!dark, now_ms);
        before != self.light
    }

    /// Forces the tone to dark (`true`) or light (`false`) without changing `system_dark` (e.g. while a capture-excluded
    /// frosted backdrop bar sits behind the island, issue 1065). Returns `true` when the target changed.
    pub fn set_forced(&mut self, dark: bool, now_ms: u64) -> bool {
        let before = self.light;
        self.retarget(!dark, now_ms);
        before != self.light
    }

    /// What the island wants over a backdrop of this brightness. Outside the two lines the brightness decides. Between them the island
    /// stays as it is, unless another picture has come to rest there: then the system's theme decides, once.
    fn wants_light_over(&mut self, luma: f32) -> bool {
        let between = (TO_LIGHT_TEXT_BELOW..=TO_DARK_TEXT_ABOVE).contains(&luma);
        let at_rest = self.last.is_some_and(|l| (l - luma).abs() < AT_REST);
        self.last = Some(luma);
        if !between {
            self.went_by = Some(luma);
        } else if at_rest && self.went_by.is_some_and(|l| (l - luma).abs() >= NEW_PICTURE) {
            self.went_by = Some(luma);
            return !self.system_dark;
        }
        wants_light_glass(self.light, luma)
    }

    /// One look at the backdrop: `Some(brightness)` while the glass runs and has been measured, `None` otherwise (the system decides).
    /// True when the target changed, so the island has to be drawn again (and the engine told the tint).
    pub fn feed(&mut self, luma: Option<f32>, now_ms: u64) -> bool {
        let before = self.light;
        let want = match luma {
            Some(l) if l.is_finite() => self.wants_light_over(l),
            _ => {
                (self.went_by, self.last) = (None, None);
                !self.system_dark
            }
        };
        self.retarget(want, now_ms);
        before != self.light
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_from_the_system_theme() {
        assert!(!Tone::new(true).wants_light(), "a dark system: dark glass, light text");
        assert!(Tone::new(true).glass_dark());
        assert!(Tone::new(false).wants_light());
        assert!(!Tone::new(false).glass_dark());
        assert_eq!(Tone::new(true).mix(0), 0.0);
        assert_eq!(Tone::new(false).mix(12_345), 1.0);
        assert!(Tone::new(true).settled(0));
    }

    #[test]
    fn the_thresholds_are_the_agreed_ones() {
        assert_eq!(TO_DARK_TEXT_ABOVE, 0.58);
        assert_eq!(TO_LIGHT_TEXT_BELOW, 0.46);
        assert_eq!(EASE_MS, 300);
    }

    #[test]
    fn a_bright_page_turns_the_text_dark_only_above_the_upper_line() {
        assert!(!wants_light_glass(false, 0.58), "exactly on the line is not above it");
        assert!(wants_light_glass(false, 0.5801));
        assert!(!wants_light_glass(false, 0.0));
        assert!(wants_light_glass(false, 1.0));
    }

    #[test]
    fn it_turns_back_only_below_the_lower_line() {
        assert!(wants_light_glass(true, 0.46), "exactly on the line is not below it");
        assert!(!wants_light_glass(true, 0.4599));
        assert!(wants_light_glass(true, 1.0));
    }

    #[test]
    fn another_picture_between_the_lines_goes_by_the_system_theme() {
        let mut t = Tone::new(true);
        assert!(t.feed(Some(0.95), 0), "a white window: dark text");
        assert!(!t.feed(Some(0.52), 250), "the first look at the desktop may be a window still fading");
        assert!(t.feed(Some(0.52), 500), "the light blue wallpaper: back to the dark theme's glass");
        assert!(t.glass_dark());
        assert!(!t.feed(Some(0.55), 750) && !t.feed(Some(0.55), 1000), "small changes there turn nothing");
        // a light system, coming from a dark window
        let mut t = Tone::new(false);
        t.feed(Some(0.05), 0);
        assert!(t.glass_dark());
        t.feed(Some(0.5), 250);
        assert!(t.feed(Some(0.5), 500) && t.wants_light());
    }

    #[test]
    fn a_moving_picture_or_a_near_one_between_the_lines_turns_nothing() {
        let mut t = Tone::new(true);
        t.feed(Some(0.95), 0);
        for (i, l) in [0.57, 0.5, 0.56, 0.48, 0.54].into_iter().enumerate() {
            assert!(!t.feed(Some(l), 250 * (i as u64 + 1)), "a video that never rests: {l}");
        }
        let mut t = Tone::new(true);
        t.feed(Some(0.6), 0);
        assert!(!t.feed(Some(0.55), 250) && !t.feed(Some(0.55), 500), "too near to be another picture");
        assert!(t.wants_light());
    }

    #[test]
    fn between_the_lines_it_stays_as_it_is() {
        for l in [0.47, 0.5, 0.52, 0.57] {
            assert!(!wants_light_glass(false, l), "dark text is not wanted at {l} when it was light text");
            assert!(wants_light_glass(true, l), "light text is not wanted at {l} when it was dark text");
        }
    }

    #[test]
    fn a_value_wandering_across_the_band_changes_it_twice_not_many_times() {
        let mut t = Tone::new(true);
        let mut changes = 0;
        // up from dark through the band to bright, wobbling around the middle of the band, then down again
        for (i, l) in [0.30, 0.50, 0.56, 0.52, 0.59, 0.55, 0.50, 0.47, 0.57, 0.50, 0.45, 0.50, 0.55].into_iter().enumerate() {
            changes += usize::from(t.feed(Some(l), i as u64 * 250));
        }
        assert_eq!(changes, 2, "to dark text at 0.59, back at 0.45");
        assert!(!t.wants_light());
    }

    #[test]
    fn islands_over_one_middling_page_take_one_tone() {
        // the report: the left island light, the others dark, one page behind all three
        assert_eq!(shared_tones(&[(true, 0.50), (false, 0.50), (false, 0.51)]), [false; 3]);
        assert_eq!(shared_tones(&[(true, 0.54), (false, 0.53), (false, 0.54)]), [true; 3]);
        // agreed already: nothing turns, whatever the mean
        assert_eq!(shared_tones(&[(true, 0.49); 3]), [true; 3]);
        assert_eq!(shared_tones(&[(false, 0.55); 3]), [false; 3]);
    }

    #[test]
    fn an_island_between_the_lines_goes_with_those_that_are_not() {
        assert_eq!(shared_tones(&[(false, 0.90), (false, 0.50), (false, 0.52)]), [true; 3]);
        assert_eq!(shared_tones(&[(true, 0.10), (true, 0.50), (true, 0.52)]), [false; 3]);
    }

    #[test]
    fn a_white_and_a_dark_window_keep_their_own_tones_and_the_one_between_stays() {
        assert_eq!(shared_tones(&[(false, 0.90), (true, 0.52), (true, 0.10)]), [true, true, false]);
        assert_eq!(shared_tones(&[(false, 0.90), (false, 0.52), (true, 0.10)]), [true, false, false]);
    }

    #[test]
    fn an_island_alone_does_as_before_and_none_is_none() {
        for (light, luma) in [(false, 0.3), (false, 0.5), (false, 0.59), (true, 0.3), (true, 0.5), (true, 0.59)] {
            assert_eq!(shared_tones(&[(light, luma)]), [wants_light_glass(light, luma)], "{light} at {luma}");
        }
        assert!(shared_tones(&[]).is_empty());
    }

    #[test]
    fn an_island_trembling_on_a_line_does_not_turn_at_every_look() {
        // the other island is clearly on the other side of the band, so going with it would undo what the line decides
        for (other, line) in [(0.9, TO_LIGHT_TEXT_BELOW), (0.1, TO_DARK_TEXT_ABOVE)] {
            let (mut now, mut turns) = (vec![other > 0.5; 2], 0);
            for i in 0..20 {
                let next = shared_tones(&[(now[0], other), (now[1], if i % 2 == 0 { line - 0.005 } else { line + 0.005 })]);
                turns += usize::from(next[1] != now[1]);
                now = next;
            }
            assert_eq!(turns, 1, "beside {other}, on the line at {line}");
        }
    }

    #[test]
    fn a_nan_changes_nothing_but_falls_back_to_the_system() {
        let mut t = Tone::new(true);
        t.feed(Some(0.9), 0);
        assert!(t.wants_light());
        // not a number: no brightness known, so the system decides (dark theme: light text)
        assert!(t.feed(Some(f32::NAN), 1000));
        assert!(!t.wants_light());
    }

    #[test]
    fn the_system_decides_while_nothing_is_known_and_again_when_the_glass_goes() {
        let mut t = Tone::new(false);
        assert!(t.wants_light(), "light system");
        assert!(!t.feed(None, 100), "nothing known: still the system's");
        // the glass runs over a dark wall
        assert!(t.feed(Some(0.1), 200));
        assert!(!t.wants_light());
        // the glass fails: back to what the system says
        assert!(t.feed(None, 5_000));
        assert!(t.wants_light());
    }

    #[test]
    fn a_new_system_theme_matters_only_while_the_backdrop_is_not_known() {
        let mut t = Tone::new(true);
        assert!(t.set_system(false, false, 10), "no glass: the island follows the theme");
        assert!(t.wants_light());
        // with a brightness known the backdrop decides; the theme is only remembered for later
        let mut t = Tone::new(true);
        t.feed(Some(0.9), 0);
        assert!(!t.set_system(false, true, 10));
        assert!(t.wants_light(), "the bright page still decides");
        assert!(t.feed(Some(0.1), 20));
        assert!(!t.wants_light());
        assert!(t.feed(None, 30), "and without a brightness the new theme (light) decides");
        assert!(t.wants_light());
    }

    #[test]
    fn the_change_is_eased_over_300_ms() {
        let mut t = Tone::new(true);
        t.feed(Some(0.9), 1_000);
        assert_eq!(t.mix(1_000), 0.0, "it starts where it was");
        let mid = t.mix(1_150);
        assert!((mid - 0.5).abs() < 1e-6, "half way at half the time: {mid}");
        assert!(t.mix(1_075) < 0.25 && t.mix(1_225) > 0.75, "slow at both ends");
        assert_eq!(t.mix(1_300), 1.0);
        assert_eq!(t.mix(9_999), 1.0);
        assert!(!t.settled(1_000) && !t.settled(1_299));
        assert!(t.settled(1_300));
        // never runs backwards or past the ends
        let mut last = 0.0;
        for ms in (1_000..1_400).step_by(10) {
            let m = t.mix(ms);
            assert!((0.0..=1.0).contains(&m) && m >= last);
            last = m;
        }
    }

    #[test]
    fn a_change_that_arrives_mid_ease_starts_from_where_the_mix_is() {
        let mut t = Tone::new(true);
        t.feed(Some(0.9), 0);
        let at = t.mix(150);
        assert!((at - 0.5).abs() < 1e-6);
        // the page goes dark again half way through
        assert!(t.feed(Some(0.1), 150));
        assert!((t.mix(150) - at).abs() < 1e-6, "no jump");
        assert!(t.mix(300) < at, "on its way back");
        assert_eq!(t.mix(450), 0.0);
    }

    #[test]
    fn feeding_the_same_value_again_changes_nothing_and_costs_no_redraw() {
        let mut t = Tone::new(true);
        t.feed(Some(0.9), 0);
        let copy = t;
        for i in 1..10 {
            assert!(!t.feed(Some(0.9), i * 250));
        }
        assert_eq!(t, copy, "not even the easing is restarted");
    }

    #[test]
    fn set_forced_eases_preserves_system_and_is_idempotent() {
        let mut t = Tone::new(true);
        assert!(t.glass_dark());
        // forcing the current target is a no-op
        let copy = t;
        assert!(!t.set_forced(true, 100));
        assert_eq!(t, copy);
        // forcing light on a dark system eases smoothly over EASE_MS
        assert!(t.set_forced(false, 1_000));
        assert!(t.wants_light());
        assert!(!t.glass_dark());
        assert_eq!(t.mix(1_000), 0.0);
        assert!((t.mix(1_000 + EASE_MS / 2) - 0.5).abs() < 1e-6);
        assert!(!t.settled(1_000 + EASE_MS - 1));
        assert_eq!(t.mix(1_000 + EASE_MS), 1.0);
        assert!(t.settled(1_000 + EASE_MS));
        // repeating the same forced target returns false and does not restart easing
        let settled = t;
        assert!(!t.set_forced(false, 2_000));
        assert_eq!(t, settled);
        // system_dark was preserved: feed(None, ...) eases back to dark
        assert!(t.feed(None, 3_000));
        assert!(!t.wants_light());
        assert!(t.glass_dark());
        assert!((t.mix(3_000 + EASE_MS / 2) - 0.5).abs() < 1e-6);
        assert_eq!(t.mix(3_000 + EASE_MS), 0.0);
    }
}
