//! Documents shown without the program that made them: Word, Excel, PowerPoint and
//! OpenDocument files, RTF and HTML as formatted text; SQLite databases, crash dumps and
//! prefetch files as a summary (`rf_win::docs` turns them into Markdown or HTML). Text and
//! structure only: no fonts, pictures or page layout.
//!
//! The file is read on a background thread; "Opening…" shows until it is ready.

use gpui::*;
use rf_ui::{FluentBuilder as _, scrollbar::{Scrollbar, ScrollbarMode}, text::Markdown};

use crate::look::viewer::{MoreItem, Prepared, Probe, Viewer};
use super::reading::{self, FontSize};
use crate::t;
use rf_win::docs::{Doc, Kind};

#[derive(Default)]
pub struct DocumentViewer {
    view: Option<Entity<DocView>>,
    epub: bool,
}

pub(super) struct DocView {
    doc: Option<Result<Markdown, String>>,
    scroll: ScrollHandle,
    font_size: Option<f32>,
}

impl DocView {
    /// Loading and parsing belong to the same job. Keep only the rendered
    /// document after conversion, including for large notebooks and sheets.
    pub(super) fn load(cx: &mut App, read: impl FnOnce() -> Result<Markdown, String> + Send + 'static) -> Entity<Self> {
        cx.new(|cx| {
            let task = cx.background_spawn(async move { read() });
            cx.spawn(async move |this, cx| {
                let doc = task.await;
                let _ = this.update(cx, |v: &mut DocView, cx| {
                    v.doc = Some(doc);
                    cx.notify();
                });
            }).detach();
            Self { doc: None, scroll: ScrollHandle::new(), font_size: None }
        })
    }

    pub(super) fn page_key(view: Option<&Entity<Self>>, key: &str, mods: &Modifiers, cx: &mut App) -> bool {
        let Some(direction) = reading::page_direction(key, mods) else { return false };
        if let Some(view) = view {
            let scroll = &view.read(cx).scroll;
            let offset = scroll.offset();
            let y = offset.y - reading::page_distance(scroll.bounds().size.height, direction);
            scroll.set_offset(point(offset.x, y.clamp(-scroll.max_offset().y, px(0.))));
            view.update(cx, |_, cx| cx.notify());
        }
        true
    }

    fn resize_text(&mut self, size: FontSize, window: &Window, cx: &mut Context<Self>) {
        let default = f32::from(window.rem_size());
        self.font_size = Some(size.apply(self.font_size.unwrap_or(default), default));
        cx.notify();
    }
}

impl Render for DocView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::theme::Palette::for_window(window);
        let page = div().id("dl-doc-scroll").size_full().overflow_y_scroll().bg(p.content_bg).text_color(p.text).px_8().py_6()
            .when_some(self.font_size, |page, size| page.text_size(px(size)));
        match &self.doc {
            Some(Err(e)) => div().size_full().p_4().text_color(p.danger).child(crate::i18n::td(e)).into_any_element(),
            Some(Ok(text)) => div().relative().size_full()
                .child(text.in_pane_with_scroll(page, Some(self.scroll.clone())))
                .child(Scrollbar::vertical("dl-doc-scrollbar", &self.scroll, ScrollbarMode::Always))
                .into_any_element(),
            _ => div().size_full().p_6().text_sm().text_color(p.text_secondary).child(t!("Açılıyor…")).into_any_element(),
        }
    }
}

fn kind(f: &Probe) -> Option<Kind> {
    if !f.is_file() {
        return None;
    }
    rf_win::docs::kind_of(&f.ext, &f.head)
}

impl Viewer for DocumentViewer {
    fn name(&self) -> &'static str {
        "document"
    }
    fn priority(&self) -> i32 {
        // ahead of the archive viewer (a docx is a zip) and the text viewer (HTML, RTF)
        -4
    }
    fn can_handle(&self, f: &Probe) -> bool {
        kind(f).is_some()
    }
    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        let path = f.path.clone();
        let kind = kind(f);
        self.epub = matches!(kind, Some(Kind::Epub));
        self.view = kind.map(|kind| DocView::load(cx, move || {
            let doc = rf_win::docs::read(&path, kind, &|s| crate::i18n::t(s).to_string()).map_err(|e| format!("{e:#}"))?;
            let source = match doc {
                Doc::Markdown(md) => md,
                Doc::Html(html) => super::markdown::html_page_as_text(&html),
            };
            Ok(Markdown::parse(&source, super::markdown::open_link))
        }));
        Prepared::new((900.0, 760.0), super::file_name(&f.path))
    }
    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        match &self.view {
            Some(v) => v.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
    fn more_menu(&self) -> Vec<MoreItem> {
        let Some(view) = self.view.as_ref().filter(|_| self.epub).cloned() else { return vec![] };
        FontSize::menu(move |size, window, cx| view.update(cx, |v, cx| v.resize_text(size, window, cx)))
    }
    fn on_key(&mut self, key: &str, mods: &Modifiers, window: &mut Window, cx: &mut App) -> bool {
        if let (true, Some(view), Some(size)) = (self.epub, &self.view, FontSize::key(key, mods)) {
            view.update(cx, |v, cx| v.resize_text(size, window, cx));
            return true;
        }
        DocView::page_key(self.view.as_ref(), key, mods, cx)
    }
    fn cleanup(&mut self) {
        self.view = None;
    }
}
