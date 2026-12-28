//! 3D models in F3D's own window over the preview: drag turns the model, the wheel zooms, the right button moves it. Only with the
//! setting on (`look_f3d`, asked in `viewer::pick_for`), F3D installed, and for the types rustyfiles does not draw itself (`crate::f3d`);
//! otherwise these files are previewed as before.

use std::time::Duration;

use gpui::*;
use rf_win::look::guest::Guest;

use crate::look::viewer::{Prepared, Probe, Viewer};
use crate::t;

#[derive(Default)]
pub struct F3dViewer {
    view: Option<Entity<ModelView>>,
}

struct ModelView {
    path: std::path::PathBuf,
    guest: Option<Guest>,
    failed: bool,
}

impl Viewer for F3dViewer {
    fn name(&self) -> &'static str {
        "f3d"
    }
    fn priority(&self) -> i32 {
        // (before the archive and text viewers: a 3mf is a zip, a step is text)
        -3
    }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && crate::f3d::is_model(&f.ext) && crate::f3d::installed()
    }
    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        let path = f.path.clone();
        self.view = Some(cx.new(|_| ModelView { path, guest: None, failed: false }));
        let mut prepared = Prepared::new((1100.0, 800.0), super::file_name(&f.path));
        prepared.drag_by_body = false;
        prepared
    }
    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        div().size_full().children(self.view.clone()).into_any_element()
    }
    fn cleanup(&mut self) {
        self.view = None;
    }
}

impl ModelView {
    fn open(&mut self, host: isize, background: Hsla, cx: &mut Context<Self>) {
        let Some(exe) = crate::f3d::viewer() else {
            self.failed = true;
            return;
        };
        let c = background.to_rgb();
        let mut args: Vec<std::ffi::OsString> = vec![self.path.clone().into_os_string()];
        // (the user's own F3D settings hold, but for what belongs to the place it is shown in)
        args.extend([format!("--background-color={:.3},{:.3},{:.3}", c.r, c.g, c.b).into(), "--filename=false".into(), "--verbose=quiet".into()]);
        self.guest = Some(Guest::open(host, &exe, &args, "vtkOpenGL"));
        // the words under the window say when the program could not show the file
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let watch = this.update(cx, |v, cx| {
                    v.failed = v.guest.as_ref().is_none_or(Guest::has_ended);
                    if v.failed {
                        cx.notify();
                    }
                    !v.failed
                });
                if !matches!(watch, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }
}

impl Render for ModelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::theme::Palette::for_window(window);
        if self.guest.is_none() && !self.failed {
            self.open(crate::look::window::hwnd_of(window), p.content_bg, cx);
        }
        let view = cx.entity().downgrade();
        let place = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let px = |v: Pixels| (f32::from(v) * window.scale_factor()).round() as i32;
                let area = [px(bounds.origin.x), px(bounds.origin.y), px(bounds.size.width), px(bounds.size.height)];
                let _ = view.update(cx, |v, _| {
                    if let Some(guest) = &v.guest {
                        guest.set_area(area);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let words = if self.failed { t!("F3D bu modeli açamadı") } else { t!("Yükleniyor…") };
        div().relative().size_full().flex().items_center().justify_center().bg(p.content_bg).text_color(p.text_secondary).child(place).child(words)
    }
}
