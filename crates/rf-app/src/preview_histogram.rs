//! Count only the preview the pane already has. Opening a histogram must not read the file again.

use super::{Palette, Preview};
use crate::t;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use rf_core::previewpane::PictureSource;
use gpui_kit::*;
use std::sync::{Arc, Weak};

type Bins = [[u32; 256]; 3];

fn count(bgra: &[u8]) -> Bins {
    let mut bins = [[0; 256]; 3];
    for pixel in bgra.chunks_exact(4) {
        // Fully transparent pixels may carry arbitrary colour.
        if pixel[3] != 0 {
            bins[0][pixel[2] as usize] += 1;
            bins[1][pixel[1] as usize] += 1;
            bins[2][pixel[0] as usize] += 1;
        }
    }
    bins
}

pub(super) struct Histogram {
    image: Weak<RenderImage>,
    source: PictureSource,
    bins: Option<Arc<Bins>>,
    _task: Task<()>,
}

impl Histogram {
    pub(super) fn request(slot: &mut Option<Self>, image: &Arc<RenderImage>, source: PictureSource, cx: &mut Context<Preview>) {
        let key = Arc::downgrade(image);
        if slot.as_ref().is_some_and(|h| h.image.ptr_eq(&key)) {
            return;
        }
        let image = image.clone();
        let work = cx.background_spawn(async move { Arc::new(count(image.as_bytes(0).unwrap_or_default())) });
        let expected = key.clone();
        let task = cx.spawn(async move |this, cx| {
            let bins = work.await;
            let _ = this.update(cx, |pane, cx| {
                if let Some(h) = &mut pane.histogram && h.image.ptr_eq(&expected) {
                    h.bins = Some(bins);
                    cx.notify();
                }
            });
        });
        *slot = Some(Self { image: key, source, bins: None, _task: task });
    }

    pub(super) fn chart(&self, p: &Palette) -> Option<AnyElement> {
        let bins = self.bins.clone()?;
        let peak = bins.iter().flatten().copied().max()?;
        if peak == 0 {
            return None;
        }
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let step = f32::from(bounds.size.width) / 256.;
                let scale = f32::from(bounds.size.height) / peak as f32;
                let bottom = bounds.origin.y + bounds.size.height;
                for (values, color) in bins.iter().zip([0xfa5151a0, 0x39df75a0, 0x5199ffa0]) {
                    for (i, &n) in values.iter().enumerate() {
                        if n == 0 {
                            continue;
                        }
                        let h = px(scale * n as f32);
                        let at = point(bounds.origin.x + px(i as f32 * step), bottom - h);
                        window.paint_quad(fill(Bounds::new(at, size(px(step), h)), rgba(color)));
                    }
                }
            },
        ).w_full().h(px(76.)).flex_shrink_0();
        let caption = match self.source {
            PictureSource::File => t!("RGB · Dosyadan önizleme"),
            PictureSource::Embedded => t!("RGB · Gömülü önizleme"),
            PictureSource::Document => t!("RGB · Belge önizlemesi"),
            PictureSource::Thumbnail => t!("RGB · Küçük resim"),
        };
        Some(v_flex().w_full().flex_shrink_0().gap_1().p_2().rounded(crate::theme::RADIUS_SM).bg(p.tile_bg)
            .child(div().text_xs().text_color(p.text_secondary).child(caption))
            .child(plot).into_any_element())
    }
}

pub(super) fn toggle(p: &Palette, cx: &mut Context<Preview>) -> impl IntoElement + use<> {
    let on = cx.global::<crate::settings::Settings>().preview_histogram;
    let label = t!("Önizleme histogramı");
    h_flex()
        .id("preview-histogram-toggle")
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .flex_shrink_0()
        .gap_2()
        .text_sm()
        .child(div().size(px(16.)).flex().items_center().justify_center().rounded(px(4.))
            .border_1().border_color(if on { p.accent } else { p.text_tertiary })
            .when(on, |d| d.bg(p.accent).child(Icon::new(L::Check).size(px(12.)).text_color(p.accent_text))))
        .child(label)
        .on_click(cx.listener(|_, _, _, cx| {
            crate::settings::update(cx, |s| s.preview_histogram = !s.preview_histogram);
            cx.notify();
        }))
}

#[cfg(test)]
mod tests {
    use super::count;

    #[test]
    fn preview_histogram_reads_bgra_and_ignores_hidden_colours() {
        let bins = count(&[0, 17, 255, 255, 1, 17, 2, 128, 7, 7, 7, 0]);
        assert_eq!(bins[0][255], 1);
        assert_eq!(bins[0][2], 1);
        assert_eq!(bins[1][17], 2);
        assert_eq!(bins[2][0], 1);
        assert_eq!(bins.iter().flatten().sum::<u32>(), 6);
    }
}
