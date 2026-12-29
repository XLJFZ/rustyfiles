//! Rendered HTML preview via the registered Windows preview handler (e.g. a WebView2
//! renderer), instead of stripping tags into plain Markdown text.
//!
//! The document viewer deliberately turns HTML into text (issues 802 and 955: GPUI's
//! built-in HTML parser crashed on saved web pages). That is safe for extraction but shows
//! source/plain text where a rendered page is expected. When a system preview handler is
//! registered for `.html` / `.htm`, let it draw the rendered page using the same STA host
//! already used by the preview pane and media players. Only with the setting `preview_html_page`
//! (`viewer::viewers_for`): off, HTML stays with the document viewer.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::*;

use crate::look::viewer::{Prepared, Probe, Viewer};
use crate::theme::Palette;

#[derive(Default)]
pub struct HtmlViewer {
    path: Option<PathBuf>,
    rect: Option<[i32; 4]>,
    owner: isize,
    epoch: u64,
    area: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Viewer for HtmlViewer {
    fn name(&self) -> &'static str {
        "html"
    }

    fn priority(&self) -> i32 {
        // ahead of the document viewer (-4), which would show HTML as plain text
        -3
    }

    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && matches!(f.ext.as_str(), "html" | "htm") && rf_win::preview_host::handler_for(&f.path).is_some()
    }

    fn prepare(&mut self, f: &Probe, _cx: &mut App) -> Prepared {
        self.path = Some(f.path.clone());
        self.rect = None;
        self.owner = 0;
        self.epoch = 0;
        Prepared::new((960.0, 760.0), super::file_name(&f.path))
    }

    fn render(&mut self, window: &mut Window, _cx: &mut App) -> AnyElement {
        let area = self.area.clone();
        let (ox, oy, aw, ah) = match self.area.get() {
            Some(b) => (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ),
            None => {
                let v = window.viewport_size();
                (0.0, 0.0, f32::from(v.width), f32::from(v.height))
            }
        };
        let scale = window.scale_factor();
        let (wx, wy) = (
            f32::from(window.bounds().origin.x) + ox,
            f32::from(window.bounds().origin.y) + oy,
        );
        let rect = [
            (wx * scale) as i32,
            (wy * scale) as i32,
            ((wx + aw) * scale) as i32,
            ((wy + ah) * scale) as i32,
        ];

        if self.rect != Some(rect) {
            let first = self.rect.is_none();
            self.rect = Some(rect);
            if first {
                self.owner = crate::look::window::hwnd_of(window);
                self.epoch = rf_win::preview_host::begin_show(self.owner);
            }
            if let Some(path) = self.path.clone() {
                let r = windows::Win32::Foundation::RECT {
                    left: rect[0],
                    top: rect[1],
                    right: rect[2],
                    bottom: rect[3],
                };
                let dark = Palette::for_window(window).dark;
                let colors = if dark {
                    rf_win::preview_host::Colors { background: 0x2B2B2B, text: 0xF0F0F0 }
                } else {
                    rf_win::preview_host::Colors { background: 0xF9F9F9, text: 0x1B1B1B }
                };
                let epoch = self.epoch;
                let owner = self.owner;
                rf_win::sta::run_preview(move |_| {
                    if first {
                        rf_win::preview_host::show_gen(epoch, owner, &path, r, &colors);
                    } else {
                        rf_win::preview_host::reposition(r);
                    }
                });
            }
        }

        div()
            .id("look-html")
            .size_full()
            .child(
                canvas(
                    move |b, window, _| {
                        if area.get() != Some(b) {
                            area.set(Some(b));
                            // (a refresh asked for while the window is being drawn is dropped: the page then kept the size from
                            // before a resize until something else redrew the window)
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    fn cleanup(&mut self) {
        self.rect = None;
        // (only what this window shows: another preview window may have the page by now)
        rf_win::preview_host::hide_for_owner(std::mem::take(&mut self.owner));
    }
}

/// The window closed (Esc, Space) without `cleanup`: without this the handler kept the file open, and its `prevhost.exe` outlived
/// the program by minutes.
impl Drop for HtmlViewer {
    fn drop(&mut self) {
        self.cleanup();
    }
}
