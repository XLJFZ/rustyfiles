//! Sounds in the grid: a sound file's tile shows its waveform, and plays while the pointer rests on it (Settings › Appearance, both
//! off by default). Moving the pointer along the waveform goes to that place in the sound.
//!
//! The waveforms are read on the background threads, a few files at a time and the last asked for first, so a folder of thousands
//! starts with what is on the screen. What was read is kept (`sound_waves`). The files are opened in a process of their own, for the
//! waveform and for playing (`sound_helper`).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::*;
use rf_core::Entry;

use crate::sound_helper::{Answer, Playing, READERS};
use crate::sound_waves::{Kept, Known};
use crate::theme::Palette;

/// Files waiting to be read; past this the oldest are let go and asked for again when their tile is drawn again.
const WAITING_MAX: usize = 256;

/// A file that could not be read (a slow share, a file in use) is asked for again after this long, this many times in all: a file
/// that hangs the reader each time must not keep it from the others.
const AGAIN_AFTER: Duration = Duration::from_secs(20);
const TRIES: u8 = 3;

const BAR: f32 = 2.0;
const GAP: f32 = 1.0;
/// The waveform's height, of the tile's picture box.
const HEIGHT: f32 = 0.62;
/// The waveform's distance from the card's sides, of the tile.
const MARGIN: f32 = 0.08;
/// The sound's length is written on a tile at least this wide.
const LENGTH_FROM: f32 = 72.0;

/// The pointer rests this long before a sound starts, so that crossing the grid is silent.
const REST: Duration = Duration::from_millis(140);
const TICK: Duration = Duration::from_millis(33);
/// The player is sent a new place at most this often while the pointer moves (as DirectLook's timeline does).
const SEEK_EVERY: Duration = Duration::from_millis(80);
/// The pointer goes this far before it moves the sound: a hand that only rests on a tile hears it from the start.
const SCRUB_AFTER: f32 = 6.0;
/// A tile not drawn for this long is gone (another folder, a closed tab, a minimized window) and its sound stops.
const GONE_AFTER: Duration = Duration::from_millis(500);

/// A sound still to be read, and the list it is drawn in.
struct Waiting {
    key: u64,
    path: PathBuf,
    view: EntityId,
}

/// A sound that could not be read.
#[derive(Clone, Copy)]
struct NotRead {
    tries: u8,
    at: Instant,
}

/// Where the tile's waveform was last drawn, and when.
#[derive(Clone, Copy)]
struct Drawn {
    left: f32,
    width: f32,
    at: Instant,
}

struct Hovered {
    path: PathBuf,
    view: EntityId,
    serial: u64,
    player: Option<Playing>,
    drawn: Rc<Cell<Drawn>>,
    /// Where the pointer was when the sound started; `None` while it has not moved over the waveform.
    rested_at: Option<f32>,
    scrubbing: bool,
    /// The place (0..1) the pointer asked for and the player was not sent yet.
    wanted: Option<f32>,
    sought: Instant,
}

#[derive(Default)]
struct State {
    /// `None` until the file of the kept ones was read; nothing else is read before.
    known: Option<Known>,
    loading: bool,
    waiting: Vec<Waiting>,
    asked: HashSet<u64>,
    not_read: HashMap<u64, NotRead>,
    reading: usize,
    hovered: Option<Hovered>,
    serial: u64,
}
impl Global for State {}

/// Whether this file is a sound whose waveform can be read (not one that is only in the cloud: reading would download it).
pub fn is_sound(e: &Entry) -> bool {
    !e.is_dir()
        && !e.is_cloud_placeholder()
        && crate::icons::category(e) == crate::icons::Category::Audio
        && rf_player::can_open(Path::new(&*e.name))
}

/// The waveform of a sound's tile on its card, `side` wide and high; `None` while it is read, and for a file that has none.
pub fn tile(path: PathBuf, e: &Entry, side: Pixels, p: &Palette, view: EntityId, cx: &mut App) -> Option<AnyElement> {
    let wave = wave(&path, e, view, cx)?;
    let hovered = cx.default_global::<State>().hovered.as_ref().filter(|h| h.path == path);
    let place = hovered.and_then(Hovered::place);
    let drawn = hovered.map(|h| h.drawn.clone());
    let wave_seconds = wave.seconds;
    let (base, played) = (p.text_tertiary, p.accent);
    let picture = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if let Some(drawn) = &drawn {
                drawn.set(Drawn { left: f32::from(bounds.origin.x), width: f32::from(bounds.size.width), at: Instant::now() });
            }
            paint(&wave.peaks, place, base, played, bounds, window);
        },
    )
    .size_full();
    let length = (f32::from(side) >= LENGTH_FROM).then(|| {
        div()
            .absolute()
            .right(px(6.))
            .bottom(px(3.))
            .text_xs()
            .text_color(p.text_tertiary)
            .child(rf_core::format::duration((wave_seconds.round() as u64).max(1)))
    });
    Some(
        div()
            .relative()
            .size(side)
            .flex_shrink_0()
            .rounded(px(6.))
            .bg(p.tile_bg)
            .px(side * MARGIN)
            .on_mouse_move(move |ev: &MouseMoveEvent, _, cx| pointer_moved(&path, f32::from(ev.position.x), cx))
            .child(picture)
            .children(length)
            .into_any_element(),
    )
}

fn paint(peaks: &[u8], place: Option<f32>, base: Hsla, played: Hsla, bounds: Bounds<Pixels>, window: &mut Window) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let bars = ((width / (BAR + GAP)) as usize).clamp(1, peaks.len());
    let pitch = width / bars as f32;
    let middle = f32::from(bounds.origin.y) + height / 2.0;
    for (i, value) in bar_heights(peaks, bars).into_iter().enumerate() {
        let tall = (value * height * HEIGHT).max(1.0);
        let left = f32::from(bounds.origin.x) + i as f32 * pitch;
        let color = if place.is_some_and(|f| (i as f32 + 0.5) / bars as f32 <= f) { played } else { base };
        window.paint_quad(fill(Bounds::new(point(px(left), px(middle - tall / 2.0)), size(px(pitch - GAP), px(tall))), color));
    }
    if let Some(f) = place {
        let tall = height * (HEIGHT + 0.14);
        let left = f32::from(bounds.origin.x) + f * (width - BAR);
        window.paint_quad(fill(Bounds::new(point(px(left), px(middle - tall / 2.0)), size(px(BAR), px(tall))), played));
    }
}

/// The peaks as `bars` bars: each is the loudest of the values it stands for.
pub(crate) fn bar_heights(peaks: &[u8], bars: usize) -> Vec<f32> {
    (0..bars)
        .map(|i| {
            let from = i * peaks.len() / bars;
            let to = ((i + 1) * peaks.len() / bars).max(from + 1).min(peaks.len());
            f32::from(peaks[from..to].iter().copied().max().unwrap_or(0)) / 255.0
        })
        .collect()
}

pub(crate) fn wave(path: &Path, e: &Entry, view: EntityId, cx: &mut App) -> Option<Kept> {
    let key = crate::sound_waves::key(path, e.size, e.modified_ms);
    let st = cx.default_global::<State>();
    if let Some(got) = st.known.as_ref().and_then(|known| known.get(&key)) {
        return got.clone();
    }
    if st.not_read.get(&key).is_some_and(|n| !may_ask_again(*n, Instant::now())) {
        return None;
    }
    if st.asked.insert(key) {
        st.waiting.push(Waiting { key, path: path.to_path_buf(), view });
        if st.waiting.len() > WAITING_MAX {
            let oldest = st.waiting.remove(0);
            st.asked.remove(&oldest.key);
        }
        if st.known.is_some() {
            read_next(cx);
        } else {
            load_known(cx);
        }
    }
    None
}

fn may_ask_again(last: NotRead, now: Instant) -> bool {
    last.tries < TRIES && now.saturating_duration_since(last.at) >= AGAIN_AFTER
}

/// Reads the waveforms kept from before, once.
fn load_known(cx: &mut App) {
    let st = cx.default_global::<State>();
    if std::mem::replace(&mut st.loading, true) {
        return;
    }
    cx.spawn(async move |cx| {
        let known = cx.background_spawn(async { crate::sound_waves::file().map(|f| crate::sound_waves::load(&f)).unwrap_or_default() }).await;
        cx.update(|cx| {
            let st = cx.default_global::<State>();
            let (kept, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut st.waiting).into_iter().partition(|w| known.contains_key(&w.key));
            st.waiting = rest;
            st.known = Some(known);
            let views: HashSet<EntityId> = kept.iter().map(|w| w.view).collect();
            for view in views {
                cx.notify(view);
            }
            read_next(cx);
        });
    })
    .detach();
}

fn read_next(cx: &mut App) {
    loop {
        let st = cx.default_global::<State>();
        if st.reading >= READERS {
            return;
        }
        let Some(Waiting { key, path, view }) = st.waiting.pop() else { return };
        st.reading += 1;
        cx.spawn(async move |cx| {
            let got = cx.background_spawn(async move { read(&path, key) }).await;
            let _ = cx.update(|cx| {
                let st = cx.default_global::<State>();
                st.reading -= 1;
                st.asked.remove(&key);
                match got {
                    Answer::NotRead => {
                        let tries = st.not_read.get(&key).map_or(0, |n| n.tries) + 1;
                        st.not_read.insert(key, NotRead { tries, at: Instant::now() });
                    }
                    Answer::Nothing => {
                        st.known.get_or_insert_default().insert(key, None);
                    }
                    Answer::Wave(wave) => {
                        st.known.get_or_insert_default().insert(key, Some(wave));
                    }
                }
                cx.notify(view);
                read_next(cx);
            });
        })
        .detach();
    }
}

/// Reads a sound's waveform and keeps it. Blocking.
fn read(path: &Path, key: u64) -> Answer {
    let got = crate::sound_helper::wave(path);
    let wave = match &got {
        Answer::Wave(wave) => Some(wave),
        // (a file that is gone or in use is no file without a waveform: only what could be read is kept as one)
        Answer::Nothing if std::fs::File::open(path).is_ok() => None,
        Answer::Nothing | Answer::NotRead => return Answer::NotRead,
    };
    if let Some(Err(e)) = crate::sound_waves::file().map(|f| crate::sound_waves::save(&f, key, wave)) {
        log::info!("a waveform was not kept: {e}");
    }
    got
}

/// The pointer came onto a sound's tile: it plays once the pointer has rested on it.
pub fn enter(path: PathBuf, view: EntityId, cx: &mut App) {
    let st = cx.default_global::<State>();
    if st.hovered.as_ref().is_some_and(|h| h.path == path) {
        return;
    }
    st.serial += 1;
    let serial = st.serial;
    let now = Instant::now();
    st.hovered = Some(Hovered {
        path: path.clone(),
        view,
        serial,
        player: None,
        drawn: Rc::new(Cell::new(Drawn { left: 0.0, width: 0.0, at: now })),
        rested_at: None,
        scrubbing: false,
        wanted: None,
        sought: now,
    });
    cx.notify(view);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REST).await;
        if !cx.update(|cx| is_current(serial, cx)) {
            return;
        }
        let opened = cx.background_spawn(async move { open_player(&path) }).await;
        let started = cx.update(|cx| {
            let Some(h) = current(serial, cx) else { return false };
            h.player = opened;
            h.drawn.set(Drawn { at: Instant::now(), ..h.drawn.get() });
            cx.notify(view);
            true
        });
        if !started {
            return;
        }
        loop {
            cx.background_executor().timer(TICK).await;
            if !cx.update(|cx| tick(serial, cx)) {
                return;
            }
        }
    })
    .detach();
}

/// The pointer left a sound's tile.
pub fn leave(path: &Path, cx: &mut App) {
    if cx.default_global::<State>().hovered.as_ref().is_some_and(|h| h.path == path) {
        stop(cx);
    }
}

/// Whatever plays stops, until the pointer comes onto a tile again.
pub fn stop(cx: &mut App) {
    if let Some(h) = cx.default_global::<State>().hovered.take() {
        cx.notify(h.view);
    }
}

fn is_current(serial: u64, cx: &mut App) -> bool {
    current(serial, cx).is_some()
}

fn current(serial: u64, cx: &mut App) -> Option<&mut Hovered> {
    cx.default_global::<State>().hovered.as_mut().filter(|h| h.serial == serial)
}

/// Sends the player where the pointer went and has the tile drawn again; `false` once the sound is over with.
fn tick(serial: u64, cx: &mut App) -> bool {
    let Some(h) = current(serial, cx) else { return false };
    if h.drawn.get().at.elapsed() > GONE_AFTER {
        stop(cx);
        return false;
    }
    h.send_wanted();
    let view = h.view;
    cx.notify(view);
    true
}

fn pointer_moved(path: &Path, x: f32, cx: &mut App) {
    let Some(h) = cx.default_global::<State>().hovered.as_mut().filter(|h| h.path == path) else { return };
    if h.player.is_none() {
        h.rested_at = Some(x);
        return;
    }
    let from = *h.rested_at.get_or_insert(x);
    if (x - from).abs() > SCRUB_AFTER {
        h.scrubbing = true;
    }
    if h.scrubbing {
        h.wanted = place_at(x, h.drawn.get());
    }
}

fn place_at(x: f32, drawn: Drawn) -> Option<f32> {
    (drawn.width > 0.0).then(|| ((x - drawn.left) / drawn.width).clamp(0.0, 1.0))
}

impl Hovered {
    fn place(&self) -> Option<f32> {
        if self.wanted.is_some() {
            return self.wanted;
        }
        self.player.as_ref()?.place()
    }

    fn send_wanted(&mut self) {
        if self.sought.elapsed() < SEEK_EVERY {
            return;
        }
        let Some(player) = self.player.as_ref() else { return };
        let Some(place) = self.wanted.take() else { return };
        self.sought = Instant::now();
        player.seek(place);
    }
}

/// Starts the sound at the volume DirectLook was left at. Blocking (it reads that volume).
fn open_player(path: &Path) -> Option<Playing> {
    crate::sound_helper::play(path.to_path_buf(), crate::look::config::LookSettings::load().look_volume)
}

#[cfg(test)]
mod tests {
    // (named one by one: `gpui::*` would bring its own `#[test]`)
    use super::{AGAIN_AFTER, Drawn, NotRead, TRIES, bar_heights, may_ask_again, place_at};
    use std::time::Instant;

    #[test]
    fn a_sound_that_could_not_be_read_is_asked_for_again_a_few_times() {
        let at = Instant::now();
        assert!(!may_ask_again(NotRead { tries: 1, at }, at), "not with the next drawing");
        assert!(may_ask_again(NotRead { tries: 1, at }, at + AGAIN_AFTER));
        assert!(!may_ask_again(NotRead { tries: TRIES, at }, at + AGAIN_AFTER * 10));
    }

    #[test]
    fn a_bar_is_the_loudest_of_its_values() {
        assert_eq!(bar_heights(&[0, 255, 51, 102], 2), vec![1.0, 0.4]);
        assert_eq!(bar_heights(&[0, 255, 51], 3), vec![0.0, 1.0, 0.2]);
        assert_eq!(bar_heights(&[128; 150], 28).len(), 28);
    }

    #[test]
    fn the_pointer_gives_a_place_inside_the_sound() {
        let drawn = Drawn { left: 100.0, width: 200.0, at: Instant::now() };
        assert_eq!(place_at(150.0, drawn), Some(0.25));
        assert_eq!(place_at(20.0, drawn), Some(0.0));
        assert_eq!(place_at(900.0, drawn), Some(1.0));
        assert_eq!(place_at(150.0, Drawn { width: 0.0, ..drawn }), None, "not drawn yet");
    }
}
