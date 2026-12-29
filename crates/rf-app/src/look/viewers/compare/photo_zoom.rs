#[derive(Clone, Copy)]
pub(super) struct PhotoZoom {
    factor: f32,
    native: bool,
    // The same image point is placed at the same fraction of each pane, unless an edge clamps it.
    focus: [f32; 2],
    anchor: [f32; 2],
}

impl Default for PhotoZoom {
    fn default() -> Self {
        Self { factor: 1., native: false, focus: [0.5; 2], anchor: [0.5; 2] }
    }
}

pub(super) struct PhotoLayout {
    pub(super) size: [f32; 2],
    pub(super) offset: [f32; 2],
    area: [f32; 2],
}

impl PhotoZoom {
    pub(super) fn layout(self, image: [f32; 2], area: [f32; 2], dpi: f32) -> PhotoLayout {
        let fit = (area[0] / image[0]).min(area[1] / image[1]);
        let scale = self.factor * if self.native { 1. / dpi } else { fit };
        let size = image.map(|length| length * scale);
        let offset = std::array::from_fn(|axis| {
            let (shown, pane) = (size[axis], area[axis]);
            if shown <= pane {
                (pane - shown) / 2.
            } else {
                (self.anchor[axis] * pane - self.focus[axis] * shown).clamp(pane - shown, 0.)
            }
        });
        PhotoLayout { size, offset, area }
    }

    pub(super) fn at_native_size(self) -> bool {
        self.native && self.factor == 1.
    }

    pub(super) fn toggle_native(&mut self, layout: &PhotoLayout, cursor: [f32; 2]) {
        if self.native {
            *self = Self::default();
        } else {
            self.reanchor(layout, cursor);
            self.native = true;
            self.factor = 1.;
        }
    }

    pub(super) fn wheel(&mut self, layout: &PhotoLayout, cursor: [f32; 2], notches: f32) -> bool {
        let limits = if self.native { 0.1..=3.0 } else { 1.0..=32.0 };
        let next = (self.factor * 1.1_f32.powf(notches)).clamp(*limits.start(), *limits.end());
        // Stop at native size when passing through it in either direction.
        let next = if (self.factor < 1. && next > 1.) || (self.factor > 1. && next < 1.) { 1. } else { next };
        if next == self.factor {
            return false;
        }
        self.reanchor(layout, cursor);
        self.factor = next;
        true
    }

    fn reanchor(&mut self, layout: &PhotoLayout, cursor: [f32; 2]) {
        for axis in 0..2 {
            self.anchor[axis] = (cursor[axis] / layout.area[axis]).clamp(0., 1.);
            self.focus[axis] = ((cursor[axis] - layout.offset[axis]) / layout.size[axis]).clamp(0., 1.);
        }
    }

    pub(super) fn pan(&mut self, layout: &PhotoLayout, delta: [f32; 2]) -> bool {
        let mut moved = false;
        for axis in 0..2 {
            let (shown, pane) = (layout.size[axis], layout.area[axis]);
            if shown > pane {
                let start = self.anchor[axis] * pane / shown;
                let end = start + (shown - pane) / shown;
                let current = self.focus[axis];
                // If the other pane set a point beyond this edge, preserve it when changing sides.
                let next = (current - delta[axis] / shown).clamp(start.min(current), end.max(current));
                if next != current {
                    self.focus[axis] = next;
                    moved = true;
                }
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: [f32; 2] = [400., 300.];
    const LANDSCAPE: [f32; 2] = [1600., 900.];
    const PORTRAIT: [f32; 2] = [800., 1600.];

    #[test]
    fn wheel_and_pan_share_relative_points_between_aspect_ratios() {
        let mut zoom = PhotoZoom::default();
        let cursor = [220., 150.];
        assert!(zoom.wheel(&zoom.layout(LANDSCAPE, AREA, 1.), cursor, 12.));
        let a = zoom.layout(LANDSCAPE, AREA, 1.);
        let b = zoom.layout(PORTRAIT, AREA, 1.);
        let point = |layout: &PhotoLayout, axis: usize| (cursor[axis] - layout.offset[axis]) / layout.size[axis];
        for axis in 0..2 {
            assert!((point(&a, axis) - point(&b, axis)).abs() < 0.00001);
        }
        assert!(zoom.pan(&b, [-20., 25.]));
        let a = zoom.layout(LANDSCAPE, AREA, 1.);
        let b = zoom.layout(PORTRAIT, AREA, 1.);
        for axis in 0..2 {
            assert!((point(&a, axis) - point(&b, axis)).abs() < 0.00001);
        }
    }

    #[test]
    fn edge_clamp_has_no_dead_travel_when_reversing_drag() {
        let mut zoom = PhotoZoom::default();
        zoom.toggle_native(&zoom.layout(PORTRAIT, AREA, 1.), [200., 150.]);
        assert!(zoom.pan(&zoom.layout(PORTRAIT, AREA, 1.), [-10000., 10000.]));
        let edge = zoom.layout(PORTRAIT, AREA, 1.);
        assert_eq!(edge.offset, [-400., 0.]);
        assert!(!zoom.pan(&edge, [-10000., 10000.]));
        assert!(zoom.pan(&edge, [1., -1.]));
        let offset = zoom.layout(PORTRAIT, AREA, 1.).offset;
        assert!((offset[0] + 399.).abs() < 0.0001);
        assert!((offset[1] + 1.).abs() < 0.0001);
    }

    #[test]
    fn native_size_uses_physical_pixels_and_second_double_click_restores_fit() {
        for dpi in [1., 1.25, 1.5, 2.] {
            let mut zoom = PhotoZoom::default();
            let fit = zoom.layout(LANDSCAPE, AREA, dpi);
            let cursor = [220., 150.];
            zoom.toggle_native(&fit, cursor);
            assert!(zoom.at_native_size());
            for image in [LANDSCAPE, PORTRAIT] {
                let actual = zoom.layout(image, AREA, dpi);
                for axis in 0..2 {
                    assert!((actual.size[axis] * dpi - image[axis]).abs() < 0.0002);
                }
            }
            let actual = zoom.layout(LANDSCAPE, AREA, dpi);
            assert!(((cursor[0] - actual.offset[0]) / actual.size[0] - 0.55).abs() < 0.00001);
            zoom.toggle_native(&actual, cursor);
            assert!(!zoom.at_native_size());
            assert_eq!(zoom.layout(LANDSCAPE, AREA, dpi).offset, fit.offset);
            assert_eq!(zoom.layout(LANDSCAPE, AREA, dpi).size, fit.size);
        }
    }

    #[test]
    fn small_previews_still_fill_the_available_space_in_fit_mode() {
        let mut zoom = PhotoZoom::default();
        let image = [100., 50.];
        let fit = zoom.layout(image, AREA, 1.5);
        assert_eq!(fit.size, [400., 200.]);
        zoom.toggle_native(&fit, [200., 150.]);
        let actual = zoom.layout(image, AREA, 1.5);
        assert!((actual.size[0] * 1.5 - image[0]).abs() < 0.00002);
    }
}
