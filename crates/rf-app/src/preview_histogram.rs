//! Count only the preview the pane already has. Opening a histogram must not read the file again.

use super::{Palette, Preview};
use crate::t;
use rf_ui::v_flex;
use rf_core::previewpane::PictureSource;
use gpui::*;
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

// GPUI snaps both edges to device pixels. In a narrow pane a whole peak can
// disappear, so draw the tallest bin sharing each column (#5042).
fn columns(values: &[u32; 256], device_width: usize) -> impl ExactSizeIterator<Item = u32> + '_ {
    let n = device_width.min(256);
    (0..n).map(move |i| {
        let group = &values[i * 256 / n..(i + 1) * 256 / n];
        group.iter().copied().max().unwrap_or_default()
    })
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
                let width = f32::from(bounds.size.width);
                let device_width = (width * window.scale_factor()) as usize;
                if device_width == 0 {
                    return;
                }
                let scale = f32::from(bounds.size.height) / peak as f32;
                let bottom = bounds.origin.y + bounds.size.height;
                for (values, color) in bins.iter().zip([0xfa5151a0, 0x39df75a0, 0x5199ffa0]) {
                    let bars = columns(values, device_width);
                    let step = width / bars.len() as f32;
                    for (i, n) in bars.enumerate() {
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

#[cfg(test)]
mod tests {
    use super::count;

    #[test]
    fn narrow_histogram_keeps_every_single_colour_peak() {
        for i in 0..256 {
            let mut values = [0; 256];
            values[i] = 7;
            let bars = super::columns(&values, 192);
            assert_eq!(bars.len(), 192);
            assert_eq!(bars.sum::<u32>(), 7);
            assert!(super::columns(&values, 320).eq(values));
        }
        let mut values = [0; 256];
        values[124..126].copy_from_slice(&[3, 7]);
        assert!(super::columns(&values, 1).eq([7]));
        assert_eq!(super::columns(&values, 0).count(), 0);
    }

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
