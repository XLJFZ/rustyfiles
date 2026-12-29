//! Videos in the grid that move with the pointer (Settings › "Slide over videos", off by default): sliding over a video's tile goes
//! through its pictures from the first to the last.
//!
//! The pictures come from the thumbnail helper's process (`video_thumb::frame`). Nothing runs while the pointer is still: each move asks
//! for the picture at its place, one at a time, always the one asked for last.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::*;
use rf_core::Entry;

use crate::theme::Palette;

/// The pointer rests this long before anything is opened, so that crossing the grid costs nothing.
const REST: Duration = Duration::from_millis(140);
/// Places along a video's tile.
const STEPS: f32 = 120.0;
const BAR: f32 = 3.0;

struct Hovered {
    path: PathBuf,
    view: EntityId,
    serial: u64,
    /// Rested on: from now on moves ask for pictures.
    open: bool,
    /// The tile's picture box: its left edge and width.
    drawn: Rc<Cell<(f32, f32)>>,
    /// Pixels a picture is made for.
    side: Rc<Cell<u32>>,
    pointer: f32,
    shown: Option<(i32, Arc<RenderImage>)>,
    busy: bool,
    /// The file gives no pictures: its thumbnail stays.
    none: bool,
}

#[derive(Default)]
struct State {
    hovered: Option<Hovered>,
    serial: u64,
}
impl Global for State {}

pub fn is_video(e: &Entry) -> bool {
    !e.is_dir() && !e.is_cloud_placeholder() && crate::icons::category(e) == crate::icons::Category::Video && crate::video_thumb::handles(Path::new(&*e.name))
}

/// The tile of `path` with the picture at the pointer over `visual`; `visual` as it is for a tile the pointer is not on.
pub fn over(path: &Path, visual: AnyElement, width: Pixels, height: Pixels, p: &Palette, cx: &mut App) -> AnyElement {
    let Some(h) = cx.default_global::<State>().hovered.as_ref().filter(|h| h.path == path) else { return visual };
    let (drawn, side) = (h.drawn.clone(), h.side.clone());
    let picture = h.shown.as_ref().map(|(_, im)| im.clone());
    let place = picture.is_some().then(|| h.step() as f32 / STEPS);
    let measure = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            drawn.set((f32::from(bounds.origin.x), f32::from(bounds.size.width)));
            side.set((f32::from(bounds.size.width.max(bounds.size.height)) * window.scale_factor()).ceil() as u32);
        },
    )
    .absolute()
    .size_full();
    let accent = p.accent;
    let path = path.to_path_buf();
    div()
        .relative()
        .w(width)
        .h(height)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(measure)
        .on_mouse_move(move |ev: &MouseMoveEvent, _, cx| pointer_moved(&path, f32::from(ev.position.x), cx))
        .map(|d| match picture {
            Some(im) => d.child(img(im).size_full().object_fit(ObjectFit::Contain)),
            None => d.child(visual),
        })
        .when_some(place, |d, place| {
            d.child(
                div().absolute().left_0().bottom_0().w_full().h(px(BAR)).rounded_full().bg(gpui::black().opacity(0.45)).child(
                    div().h_full().w(relative(place)).rounded_full().bg(accent),
                ),
            )
        })
        .into_any_element()
}

/// The pointer came onto a tile, at `x` in the window.
pub fn enter(path: PathBuf, x: f32, view: EntityId, cx: &mut App) {
    if cx.default_global::<State>().hovered.as_ref().is_some_and(|h| h.path == path) {
        return;
    }
    stop(cx);
    let st = cx.default_global::<State>();
    st.serial += 1;
    let serial = st.serial;
    st.hovered = Some(Hovered {
        path,
        view,
        serial,
        open: false,
        drawn: Rc::default(),
        side: Rc::default(),
        pointer: x,
        shown: None,
        busy: false,
        none: false,
    });
    cx.notify(view);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REST).await;
        cx.update(|cx| {
            let Some(h) = current(serial, cx) else { return };
            h.open = true;
            next_frame(serial, cx);
        });
    })
    .detach();
}

/// The pointer left a tile.
pub fn leave(path: &Path, cx: &mut App) {
    if cx.default_global::<State>().hovered.as_ref().is_some_and(|h| h.path == path) {
        stop(cx);
    }
}

/// The tile is its thumbnail again, until the pointer comes onto one the next time.
pub fn stop(cx: &mut App) {
    let Some(h) = cx.default_global::<State>().hovered.take() else { return };
    release(h.shown.map(|(_, im)| im), cx);
    cx.notify(h.view);
}

fn current(serial: u64, cx: &mut App) -> Option<&mut Hovered> {
    cx.default_global::<State>().hovered.as_mut().filter(|h| h.serial == serial)
}

fn pointer_moved(path: &Path, x: f32, cx: &mut App) {
    let Some(h) = cx.default_global::<State>().hovered.as_mut().filter(|h| h.path == path) else { return };
    let before = h.step();
    h.pointer = x;
    if !h.open {
        return;
    }
    let slides = !h.none && h.step() != before;
    let serial = h.serial;
    next_frame(serial, cx);
    if slides {
        crate::hover_tip::slide(cx);
    }
}

impl Hovered {
    /// The picture the pointer asks for.
    fn step(&self) -> i32 {
        let (left, width) = self.drawn.get();
        video_step(self.pointer, left, width)
    }
}

fn video_step(x: f32, left: f32, width: f32) -> i32 {
    if width <= 0.0 {
        return 0;
    }
    (((x - left) / width).clamp(0.0, 1.0) * STEPS).round() as i32
}

fn next_frame(serial: u64, cx: &mut App) {
    let Some(h) = current(serial, cx) else { return };
    let step = h.step();
    if h.busy || h.none || h.shown.as_ref().is_some_and(|(s, _)| *s == step) {
        return;
    }
    h.busy = true;
    let (path, side, place) = (h.path.clone(), h.side.get().clamp(96, 1024), step as f32 / STEPS);
    cx.spawn(async move |cx| {
        let got = cx.background_spawn(async move { crate::video_thumb::frame(&path, side, place).and_then(|b| crate::image_cache::to_render_image(&b)) }).await;
        cx.update(|cx| {
            let Some(h) = current(serial, cx) else { return };
            h.busy = false;
            h.none = got.is_none();
            let view = h.view;
            let Some(im) = got else { return };
            let old = h.shown.replace((step, im));
            release(old.map(|(_, im)| im), cx);
            cx.notify(view);
            // (the pointer may have gone on meanwhile)
            next_frame(serial, cx);
        });
    })
    .detach();
}

/// Takes a picture out of the windows' atlases, once the update that may still draw it is over (see `ImageCache::release_evicted`).
fn release(picture: Option<Arc<RenderImage>>, cx: &mut App) {
    if let Some(im) = picture {
        cx.defer(move |cx| cx.drop_image(im, None));
    }
}

#[cfg(test)]
mod tests {
    // (named one by one: `gpui::*` would bring its own `#[test]`)
    use super::{STEPS, is_video, video_step};

    #[test]
    fn a_video_goes_from_edge_to_edge() {
        assert_eq!(video_step(100.0, 100.0, 200.0), 0);
        assert_eq!(video_step(200.0, 100.0, 200.0), (STEPS / 2.0) as i32);
        assert_eq!(video_step(900.0, 100.0, 200.0), STEPS as i32);
        assert_eq!(video_step(150.0, 0.0, 0.0), 0, "not drawn yet");
    }

    #[test]
    fn only_videos_move() {
        let file = |name: &str| rf_core::Entry::new(name, rf_core::EntryKind::File, 1, 0, 0, 0);
        assert!(is_video(&file("a.mp4")) && !is_video(&file("a.png")));
        assert!(!is_video(&rf_core::Entry::new("a.mp4", rf_core::EntryKind::Dir, 0, 0, 0, 0)));
    }
}
