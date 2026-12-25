//! PDF: Windows' own PDF engine (`rf_win::look::pdf`) on a worker thread. Pages are laid out at
//! their real proportions right away and rendered as they scroll into view, at the window's
//! width; only the pages near the view are kept in memory.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use rf_ui::scrollbar::{Scrollbar, ScrollbarMode};
use super::reading;
use rf_ui::{Icon, IconName as L};
use gpui::*;
use rf_ui::{FluentBuilder as _, v_flex};
use rf_win::look::pdf::{Pdf, PdfError};
use rf_win::thumbs::Bgra;

use crate::look::config::LookSettings;
use crate::look::viewer::{Prepared, Probe, ThemeChoice, Viewer};
use crate::t;

/// Pages kept rendered around the one in view.
const KEEP: usize = 6;
/// How long the window's width must stay the same before the pages are rendered again for it (no re-render on every resize pixel).
const SETTLE: Duration = Duration::from_millis(150);
const GAP: f32 = 12.0;
const PAD: f32 = 16.0;

fn pdf_margins(borderless: bool) -> (f32, f32) {
    if borderless { (0.0, 4.0) } else { (PAD, GAP) }
}

enum Out {
    Page { page: u32, width: u32, img: Bgra },
    /// The real sizes of pages `from..` (until then they are assumed to be the first page's).
    Sizes { from: usize, sizes: Vec<(f32, f32)> },
}

/// Pages whose size is read between two renders (a long PDF opens without reading them all).
const SIZES_AT_ONCE: usize = 64;

/// The picture the GPU draws, taking the rendered page over (no copy of its buffer).
fn render_image(b: Bgra) -> Option<Arc<RenderImage>> {
    let buf = image::RgbaImage::from_raw(b.width, b.height, b.data)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

/// The size of a page on the screen in device pixels: `avail` DIPs wide, but never larger than 2x the page's own size.
///
/// The page is rendered at exactly this size. It used to be rendered up to 128 px wider and shrunk to fit, which blurred its text at
/// nearly every window width (issue 5563: 1024 px of page shown 928 px wide).
fn page_pixels(avail: f32, (pw, ph): (f32, f32), scale: f32) -> (u32, u32) {
    let w = (avail.min(pw * 2.0) * scale).round().max(1.0);
    (w as u32, (w * ph / pw.max(1.0)).round().max(1.0) as u32)
}

/// Whether to ask for a page `want` pixels wide. While the window is being resized (not `settled`) a page keeps the picture it has,
/// stretched, and one without a picture is asked for once only.
fn asks_for(want: u32, have: Option<u32>, pending: &HashSet<(u32, u32)>, page: u32, settled: bool) -> bool {
    have != Some(want)
        && !pending.contains(&(page, want))
        && (settled || (have.is_none() && !pending.iter().any(|(p, _)| *p == page)))
}

#[derive(Default)]
pub struct PdfViewer {
    view: Option<Entity<PdfView>>,
    /// The file opened off the UI thread (a network drive), see `Viewer::loader`.
    opened: Option<Opened>,
}

/// A PDF opened by its worker: the page sizes (or why it can't be shown) and the worker's channels.
pub(crate) struct Opened {
    result: Result<Vec<(f32, f32)>, String>,
    req: mpsc::Sender<(u32, u32)>,
    out: futures::channel::mpsc::UnboundedReceiver<Out>,
}

/// Starts the worker for `path` and waits up to `wait` for it to open the file and report the
/// page count and the first page's size (the window takes its shape; the other pages' sizes
/// follow while it is open), not for any rendering.
pub(crate) fn open_pdf(path: PathBuf, wait: Duration) -> Opened {
    let (opened_tx, opened_rx) = mpsc::channel::<Result<Vec<(f32, f32)>, String>>();
    let (req, req_rx) = mpsc::channel::<(u32, u32)>();
    let (out_tx, out) = futures::channel::mpsc::unbounded::<Out>();
    std::thread::Builder::new()
        .name("directlook-pdf".into())
        .spawn(move || worker(path, opened_tx, req_rx, out_tx))
        .ok();
    let result = opened_rx.recv_timeout(wait).unwrap_or_else(|_| Err(t!("PDF açılamadı.").to_string()));
    Opened { result, req, out }
}

/// The same pages for the preview pane, on `bg`; None when Windows' engine cannot show the file (a password, a damaged file).
pub(crate) fn pane_view(opened: Opened, bg: Hsla, cx: &mut App) -> Option<Entity<PdfView>> {
    let Opened { result, req, out } = opened;
    let sizes = result.ok().filter(|s| !s.is_empty())?;
    Some(cx.new(|cx| {
        // the window lives on after the file: its pictures are given back when another one is selected
        cx.on_release(|v: &mut PdfView, cx| v.images.drain().for_each(|(_, (_, img))| cx.drop_image(img, None))).detach();
        PdfView { pane: Some(bg), ..PdfView::new(sizes, None, req, out, cx) }
    }))
}

impl Viewer for PdfViewer {
    fn name(&self) -> &'static str {
        "pdf"
    }
    fn priority(&self) -> i32 {
        -1
    }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && (f.ext == "pdf" || f.head.starts_with(b"%PDF-"))
    }
    fn loader(&self) -> Option<fn(&Probe) -> crate::look::viewer::Loaded> {
        // off the UI thread a slow share may take its time
        Some(|f| Box::new(open_pdf(f.path.clone(), Duration::from_secs(120))))
    }
    fn take_loaded(&mut self, loaded: crate::look::viewer::Loaded) {
        self.opened = loaded.downcast::<Opened>().ok().map(|o| *o);
    }
    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        let name = super::file_name(&f.path);
        let Opened { result, req: req_tx, out: out_rx } = self.opened.take().unwrap_or_else(|| open_pdf(f.path.clone(), Duration::from_secs(5)));
        let (sizes, error) = match result {
            Ok(s) if !s.is_empty() => (s, None),
            Ok(_) => (Vec::new(), Some(t!("Bu PDF'te sayfa yok.").to_string())),
            Err(e) => (Vec::new(), Some(e)),
        };
        let pages = sizes.len();
        let first = sizes.first().copied().unwrap_or((794.0, 1123.0)); // A4
        self.view = Some(cx.new(|cx| {
            let mut view = PdfView::new(sizes, error, req_tx, out_rx, cx);
            // The thumb needs an estimate for the pages that have yet to be drawn.
            view.list = view.list.with_uniform_item_height(px(first.1 + GAP));
            view
        }));
        let title = match pages {
            0 => name,
            1 => format!("{}: {name}", t!("1 sayfa")),
            n => format!("{n} {}: {name}", t!("sayfa")),
        };
        // the window takes the first page's shape, a bit wider for the margins
        let (pad, _) = pdf_margins(cx.global::<LookSettings>().look_pdf_borderless);
        let mut p = Prepared::new((first.0 + 2.0 * pad, first.1 + 2.0 * pad), title);
        p.fit_ratio = 0.85;
        p.theme = Some(ThemeChoice::Dark);
        p.drag_by_body = false;
        p
    }
    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        self.view.as_ref().map_or_else(|| div().into_any_element(), |v| v.clone().into_any_element())
    }
    fn on_key(&mut self, key: &str, mods: &Modifiers, _window: &mut Window, cx: &mut App) -> bool {
        let Some(direction) = reading::page_direction(key, mods) else { return false };
        if let Some(view) = &self.view {
            view.update(cx, |v, cx| {
                reading::scroll_list(&v.list, direction);
                cx.notify();
            });
        }
        true
    }
    fn cleanup(&mut self) {
        // dropping the view closes the request channel: the worker ends
        self.view = None;
    }
}

fn worker(path: PathBuf, opened: mpsc::Sender<Result<Vec<(f32, f32)>, String>>, req: mpsc::Receiver<(u32, u32)>, out: futures::channel::mpsc::UnboundedSender<Out>) {
    let pdf = match Pdf::open(&path, None) {
        Ok(p) => p,
        Err(e) => {
            let msg = match e.downcast_ref::<PdfError>() {
                Some(PdfError::Password) => t!("Bu PDF parola ile korunuyor; DirectLook parolalı PDF'leri henüz açmıyor."),
                _ => t!("Bu dosya PDF olarak okunamadı; bozuk olabilir."),
            };
            let _ = opened.send(Err(msg.to_string()));
            return;
        }
    };
    // the first page's size now (every page assumed that size), the rest between renders
    let count = pdf.page_count() as usize;
    let first = if count > 0 { pdf.page_size(0).unwrap_or((794.0, 1123.0)) } else { (794.0, 1123.0) };
    if opened.send(Ok(vec![first; count])).is_err() {
        return;
    }
    let mut next_size = 1usize;
    loop {
        let first = if next_size < count {
            match req.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => {
                    let to = (next_size + SIZES_AT_ONCE).min(count);
                    let sizes = (next_size..to).map(|i| pdf.page_size(i as u32).unwrap_or(first)).collect();
                    if out.unbounded_send(Out::Sizes { from: next_size, sizes }).is_err() {
                        return;
                    }
                    next_size = to;
                    continue;
                }
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        } else {
            match req.recv() {
                Ok(r) => r,
                Err(_) => return,
            }
        };
        // a fast scroll queues many pages: the newest requests are the ones in view
        let mut batch = vec![first];
        batch.extend(req.try_iter());
        for (page, width) in batch.into_iter().rev() {
            match pdf.render(page, width) {
                Ok(img) => {
                    if out.unbounded_send(Out::Page { page, width, img }).is_err() {
                        return;
                    }
                }
                Err(e) => log::warn!("pdf page {page}: {e:#}"),
            }
        }
    }
}

pub struct PdfView {
    /// Page sizes in DIPs.
    sizes: Vec<(f32, f32)>,
    error: Option<String>,
    list: ListState,
    images: HashMap<u32, (u32, Arc<RenderImage>)>,
    pending: HashSet<(u32, u32)>,
    req: mpsc::Sender<(u32, u32)>,
    /// The window's width in device pixels at the last draw.
    window_width: Option<u32>,
    /// Waits for the window's width to stay the same (`SETTLE`); None once it has.
    settling: Option<Task<()>>,
    /// Drawn in the preview pane, on this colour; None in DirectLook's own window.
    pane: Option<Hsla>,
    /// The width of the view as it was last drawn: the pane is only a part of its window.
    width: Rc<Cell<f32>>,
    _task: Task<()>,
}

impl PdfView {
    fn new(
        sizes: Vec<(f32, f32)>,
        error: Option<String>,
        req: mpsc::Sender<(u32, u32)>,
        mut out: futures::channel::mpsc::UnboundedReceiver<Out>,
        cx: &mut Context<Self>,
    ) -> Self {
        let list = ListState::new(sizes.len(), ListAlignment::Top, px(800.));
        let task = cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(o) = out.next().await {
                let (page, width, img) = match o {
                    Out::Page { page, width, img } => (page, width, img),
                    Out::Sizes { from, sizes } => {
                        if this.update(cx, |v, cx| v.set_sizes(from, sizes, cx)).is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let Some(ri) = render_image(img) else { continue };
                let ok = this.update(cx, |v, cx| {
                    v.pending.remove(&(page, width));
                    if let Some((_, old)) = v.images.insert(page, (width, ri)) {
                        cx.drop_image(old, None);
                    }
                    v.evict(cx);
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        });
        Self { sizes, error, list, images: HashMap::new(), pending: HashSet::new(), req, window_width: None, settling: None, pane: None, width: Rc::default(), _task: task }
    }

    /// Real sizes of pages that were assumed to be the first page's size: only pages that differ
    /// are measured again.
    fn set_sizes(&mut self, from: usize, sizes: Vec<(f32, f32)>, cx: &mut Context<Self>) {
        let mut changed = false;
        for (k, s) in sizes.into_iter().enumerate() {
            let i = from + k;
            if let Some(old) = self.sizes.get_mut(i) {
                if *old != s {
                    *old = s;
                    self.list.splice(i..i + 1, 1);
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// Drops rendered pages far from the one in view.
    fn evict(&mut self, cx: &mut Context<Self>) {
        let top = self.list.logical_scroll_top().item_ix as i64;
        let far: Vec<u32> = self.images.keys().copied().filter(|&p| (p as i64 - top).abs() > KEEP as i64).collect();
        for p in far {
            if let Some((_, img)) = self.images.remove(&p) {
                cx.drop_image(img, None);
            }
        }
    }

    /// Notes the window's width: after a change the pages are rendered again once it has stayed the same for `SETTLE`.
    fn watch_width(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = (f32::from(window.bounds().size.width) * window.scale_factor()).round() as u32;
        // (the first width is no change: the first pages are rendered at once)
        if self.window_width.replace(now).is_none_or(|before| before == now) {
            return;
        }
        self.settling = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |v, cx| {
                v.settling = None;
                cx.notify();
            });
        }));
    }

    fn render_page(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(&(pw, ph)) = self.sizes.get(ix) else { return div().into_any_element() };
        let (pad, gap) = if self.pane.is_some() { (GAP, GAP) } else { pdf_margins(cx.global::<LookSettings>().look_pdf_borderless) };
        let known = self.width.get();
        let view = if known > 0.0 { known } else { f32::from(window.bounds().size.width) };
        let avail = (view - 2.0 * pad).max(100.0);
        let pane = self.pane.is_some();
        let scale = window.scale_factor();
        let (want, want_h) = page_pixels(avail, (pw, ph), scale);
        let page = ix as u32;
        let have = self.images.get(&page).map(|(width, img)| (*width, img.clone()));
        // (the pane does not ask for a page before its width is known: one as wide as the window would be drawn for nothing)
        let ready = known > 0.0 || self.pane.is_none();
        if ready && asks_for(want, have.as_ref().map(|(width, _)| *width), &self.pending, page, self.settling.is_none()) {
            self.pending.insert((page, want));
            let _ = self.req.send((page, want));
        }
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(px(pad))
            .pt(px(if ix == 0 { pad } else { 0. }))
            .pb(px(if ix + 1 == self.sizes.len() { pad } else { gap }))
            .child(
                div()
                    // (the pane: by its shape, as the list keeps the heights it measured and the pane's width changes)
                    .map(|d| if pane { d.w_full().max_w(px(pw * 2.0)).aspect_ratio(pw.max(1.0) / ph.max(1.0)) } else { d.w(px(want as f32 / scale)).h(px(want_h as f32 / scale)) })
                    .bg(gpui::rgb(0xFFFFFF))
                    .shadow_md()
                    // an older render stretches until the sharp one arrives
                    .when_some(have, |d, (_, img)| d.child(gpui::img(img).size_full().object_fit(ObjectFit::Fill))),
            )
            .into_any_element()
    }
}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch_width(window, cx);
        if let Some(e) = &self.error {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(L::File).size(px(40.)))
                .child(div().max_w(px(420.)).text_center().child(e.clone()))
                .into_any_element();
        }
        let (width, me) = (self.width.clone(), cx.entity().downgrade());
        div()
            .relative()
            .size_full()
            .bg(self.pane.unwrap_or(gpui::rgb(0x2B2B2B).into()))
            // another width needs sharper (or smaller) pages
            .child(
                canvas(
                    move |bounds, window, _| {
                        let now = f32::from(bounds.size.width);
                        if width.replace(now) != now {
                            window.on_next_frame(move |_, cx| {
                                let _ = me.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(list(self.list.clone(), cx.processor(|this, ix, window, cx| this.render_page(ix, window, cx))).size_full())
            .child(Scrollbar::measured("pdf-scrollbar", &self.list,
                if self.pane.is_some() { crate::folder_view::scrollbar_mode() } else { ScrollbarMode::Always }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{GAP, PAD, pdf_margins};

    #[test]
    fn pdf_margins_follow_borderless_setting() {
        assert_eq!(pdf_margins(false), (PAD, GAP));
        assert_eq!(pdf_margins(true), (0.0, 4.0));
    }

    use super::{HashSet, asks_for, page_pixels};

    /// Issue 5563: a page is rendered as wide as it is shown, not wider and shrunk, on a scaled display too.
    #[test]
    fn a_page_is_rendered_at_the_size_it_is_shown() {
        let a4 = (793.7, 1122.5);
        assert_eq!(page_pixels(928.0, a4, 1.0), (928, 1312));
        assert_eq!(page_pixels(928.0, a4, 1.5), (1392, 1969));
        assert_eq!(page_pixels(5000.0, a4, 1.0).0, 1587, "never larger than twice the page's own size");
        assert_eq!(page_pixels(100.0, (0.0, 0.0), 1.0), (1, 1), "a page without a size");
    }

    #[test]
    fn pages_are_rendered_again_once_the_window_has_its_new_width() {
        let none = HashSet::new();
        assert!(asks_for(900, None, &none, 0, true), "a page just opened");
        assert!(!asks_for(900, Some(900), &none, 0, true), "already sharp");
        assert!(asks_for(901, Some(900), &none, 0, true), "one pixel off is blurred too");
        assert!(!asks_for(901, Some(900), &none, 0, false), "not on every pixel of a resize");
        let asked = HashSet::from([(0, 900)]);
        assert!(!asks_for(900, None, &asked, 0, true), "asked for once");
        assert!(!asks_for(901, None, &asked, 0, false), "nor for every width a new page passes through");
        assert!(asks_for(901, None, &asked, 1, false), "another page");
        assert!(asks_for(901, None, &asked, 0, true), "the width it ends at");
    }
}
