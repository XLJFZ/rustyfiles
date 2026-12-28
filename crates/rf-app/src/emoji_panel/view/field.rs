//! Shaped single-line search text for the non-activating emoji panel (issue 5981).

use std::ops::Range;
use std::sync::Arc;

use gpui::{App, Bounds, ContentMask, DecorationRun, Element, ElementId, Entity, GlobalElementId, Hsla, InspectorElementId, LayoutId, LineLayout, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, Style, TextAlign, TextRun, Window, fill, point, px, relative, size};
use rf_ui::input::{Edges, first_strong_is_rtl, grapheme_stop, has_rtl, inset, reveal};
use rf_ui::tokens::{BORDER, input};
use unicode_segmentation::UnicodeSegmentation;

use super::Panel;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Drag {
    #[default]
    None,
    Caret,
    Hold,
}

#[derive(Default)]
pub(super) struct FieldState {
    pub scroll_x: Pixels,
    pub drag: Drag,
    pub layout: Option<FieldLayout>,
}

pub(super) struct FieldLayout {
    line: Arc<LineLayout>,
    text: SharedString,
    origin: Point<Pixels>,
    line_height: Pixels,
    width: Pixels,
    rtl: bool,
    empty: bool,
}

fn glyph_spans(line: &LineLayout, width: Pixels) -> Vec<(usize, Pixels, Pixels)> {
    let mut raw: Vec<(usize, Pixels)> = line.runs.iter()
        .flat_map(|r| r.glyphs.iter().map(|g| (g.index, g.position.x)))
        .collect();
    raw.sort_unstable_by_key(|g| g.1);
    let mut spans = Vec::with_capacity(raw.len());
    let mut rest = raw.as_slice();
    while let Some(&(index, lo)) = rest.first() {
        let n = rest.partition_point(|g| g.1 == lo);
        let hi = rest.get(n).map_or(width, |g| g.1);
        spans.push((index, lo, hi));
        rest = &rest[n..];
    }
    spans
}

fn glyph_is_rtl(text: &str, index: usize, fallback_rtl: bool) -> bool {
    let g = text.get(index..).and_then(|s| s.graphemes(true).next()).unwrap_or("");
    if has_rtl(g) {
        true
    } else if g.chars().any(|c| c.is_ascii_alphanumeric() || c.is_alphabetic()) {
        false
    } else {
        fallback_rtl
    }
}

fn next_grapheme(text: &str, index: usize) -> usize {
    text.get(index..).and_then(|s| s.graphemes(true).next()).map_or(text.len(), |g| index + g.len())
}

fn caret_local_x(line: &LineLayout, text: &str, index: usize, width: Pixels, rtl: bool) -> Pixels {
    let at = index.min(text.len());
    if !has_rtl(text) {
        return line.x_for_index(at);
    }
    // GPUI's LineLayout::x_for_index returns the glyph's left physical edge, which is the
    // trailing side of an RTL glyph; resolve caret edges from sorted physical spans instead (issue 5981).
    let spans = glyph_spans(line, width);
    if let Some(&(i, lo, hi)) = spans.iter().find(|&&(i, _, _)| i == at) {
        return if glyph_is_rtl(text, i, rtl) { hi } else { lo };
    }
    if let Some(&(i, lo, hi)) = spans.iter().filter(|&&(i, _, _)| i < at).max_by_key(|&&(i, _, _)| i) {
        return if glyph_is_rtl(text, i, rtl) { lo } else { hi };
    }
    if rtl { width } else { Pixels::ZERO }
}

fn selection_spans(line: &LineLayout, text: &str, width: Pixels, range: Range<usize>) -> Vec<Range<Pixels>> {
    if range.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let start = range.start.min(text.len());
    let end = range.end.min(text.len());
    if start >= end {
        return Vec::new();
    }
    if !has_rtl(text) {
        let a = line.x_for_index(start);
        let b = line.x_for_index(end);
        return vec![a.min(b)..a.max(b)];
    }
    let mut out = Vec::new();
    Edges::new(line.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| (g.index, g.position.x))), width)
        .spans(start..end, |span| out.push(span));
    out
}

impl FieldLayout {
    pub(super) fn hit(&self, at: Point<Pixels>) -> usize {
        if self.empty { return 0; }
        let x = at.x - self.origin.x;
        if !has_rtl(&self.text) {
            let i = if x < Pixels::ZERO {
                0
            } else if x >= self.width {
                self.text.len()
            } else {
                self.line.closest_index_for_x(x)
            };
            return grapheme_stop(&self.text, i);
        }
        let spans = glyph_spans(&self.line, self.width);
        let Some(&(first_i, _, _)) = spans.first() else { return 0 };
        let Some(&(last_i, _, _)) = spans.last() else { return 0 };
        if x < Pixels::ZERO {
            return if glyph_is_rtl(&self.text, first_i, self.rtl) { next_grapheme(&self.text, first_i) } else { first_i };
        }
        if x >= self.width {
            return if glyph_is_rtl(&self.text, last_i, self.rtl) { last_i } else { next_grapheme(&self.text, last_i) };
        }
        let &(index, lo, hi) = spans.iter().find(|&&(_, lo, hi)| x < hi || lo == hi).unwrap_or(&spans[spans.len() - 1]);
        let left_half = x < lo + (hi - lo) / 2.;
        let is_rtl = glyph_is_rtl(&self.text, index, self.rtl);
        if left_half == is_rtl { next_grapheme(&self.text, index) } else { index }
    }

    fn caret_x(&self, index: usize) -> Pixels {
        if self.empty {
            self.origin.x
        } else {
            self.origin.x + caret_local_x(&self.line, &self.text, index, self.width, self.rtl)
        }
    }
}

pub(super) struct SearchText {
    panel: Entity<Panel>,
    text: SharedString,
    placeholder: SharedString,
    caret: usize,
    selection: Range<usize>,
    accent: Option<Range<usize>>,
    typing: bool,
    text_color: Hsla,
    placeholder_color: Hsla,
    caret_color: Hsla,
}

impl SearchText {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        panel: Entity<Panel>,
        text: SharedString,
        placeholder: SharedString,
        caret: usize,
        selection: Range<usize>,
        accent: Option<Range<usize>>,
        typing: bool,
        text_color: Hsla,
        placeholder_color: Hsla,
        caret_color: Hsla,
    ) -> Self {
        Self { panel, text, placeholder, caret, selection, accent, typing, text_color, placeholder_color, caret_color }
    }
}

impl Element for SearchText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let style = window.text_style();
        let em = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let empty = self.text.is_empty();
        let shown = if empty { self.placeholder.clone() } else { self.text.clone() };
        let color = if empty { self.placeholder_color } else { self.text_color };
        let run = TextRun { len: shown.len(), font: style.font(), color, background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().layout_line(&shown, em, &[run], None);
        let width = line.width;
        let rtl = if empty { window.is_layout_rtl() } else { first_strong_is_rtl(&shown) };
        let align = if !empty && width > bounds.size.width {
            TextAlign::Left
        } else if rtl {
            TextAlign::Right
        } else {
            TextAlign::Left
        };
        let caret_local = if empty {
            if rtl { bounds.size.width } else { Pixels::ZERO }
        } else {
            caret_local_x(&line, &shown, self.caret, width, rtl)
        };
        self.panel.update(cx, |panel, _| {
            let Some(c) = &mut panel.content else { return };
            if empty || width + input::CARET_ROOM <= bounds.size.width {
                c.field.scroll_x = Pixels::ZERO;
            } else {
                c.field.scroll_x = reveal(c.field.scroll_x, caret_local, width, bounds.size.width, input::CARET_ROOM);
            }
            // Anchor an overflowing RTL placeholder to the right edge so its start stays visible (issue 5981).
            let x_inset = if empty && rtl {
                bounds.size.width - width
            } else {
                inset(align, bounds.size.width, width)
            };
            let origin = point(
                bounds.origin.x + x_inset - c.field.scroll_x,
                bounds.origin.y + (bounds.size.height - line_height) / 2.,
            );
            c.field.layout = Some(FieldLayout { line, text: shown, origin, line_height, width, rtl, empty });
        });
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let dragging = self.panel.read(cx).dragging();
        if dragging {
            // Track outside the field bounds so dragging left/right selects to the start or end (issue 5981).
            let panel = self.panel.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && ev.dragging() {
                    panel.update(cx, |v, cx| v.drag_field(ev.position, cx));
                }
            });
            let panel = self.panel.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && ev.button == MouseButton::Left {
                    panel.update(cx, |v, cx| v.end_drag(cx));
                }
            });
        }
        let selection_bg = cx.global::<rf_ui::Theme>().selection();
        let (caret, selection, accent, typing, text_color, placeholder_color, caret_color) = (
            self.caret, self.selection.clone(), self.accent.clone(), self.typing,
            self.text_color, self.placeholder_color, self.caret_color,
        );
        let snapshot = {
            let panel = self.panel.read(cx);
            panel.content.as_ref().and_then(|c| c.field.layout.as_ref()).map(|l| {
                (l.line.clone(), l.text.clone(), l.origin, l.line_height, l.width, l.empty, l.caret_x(caret))
            })
        };
        let Some((line, text, origin, h, width, empty, caret_x)) = snapshot else { return };
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let top = origin.y;
            let has_selection = !selection.is_empty();
            if !empty && has_selection {
                for span in selection_spans(&line, &text, width, selection) {
                    let band = Bounds::new(point(origin.x + span.start, top), size(span.end - span.start, h));
                    window.paint_quad(fill(band, selection_bg));
                }
            }
            if !empty && let Some(range) = accent {
                for span in selection_spans(&line, &text, width, range) {
                    let bar = Bounds::new(point(origin.x + span.start, top + h - BORDER), size(span.end - span.start, BORDER));
                    window.paint_quad(fill(bar, text_color));
                }
            }
            let ink = DecorationRun {
                len: line.len as u32,
                color: if empty { placeholder_color } else { text_color },
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let _ = line.paint(origin, h, TextAlign::Left, None, &[ink], window, cx);
            if typing && (empty || !has_selection) {
                let x = if empty {
                    if window.is_layout_rtl() { bounds.right() - BORDER } else { bounds.origin.x }
                } else {
                    caret_x.min(bounds.right() - BORDER).max(bounds.origin.x)
                };
                let caret_h = px(16.).min(bounds.size.height);
                let caret_y = bounds.origin.y + (bounds.size.height - caret_h) / 2.;
                window.paint_quad(fill(Bounds::new(point(x, caret_y), size(BORDER, caret_h)), caret_color));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{FontId, GlyphId, ShapedGlyph, ShapedRun};

    fn shaped(text: &'static str, stops: &[usize]) -> FieldLayout {
        let width = px(10. * stops.len() as f32);
        let glyphs = stops.iter().enumerate().map(|(i, &index)| ShapedGlyph {
            id: GlyphId(0), index, position: point(px(i as f32 * 10.), px(0.)), is_emoji: false,
        }).collect();
        let line = Arc::new(LineLayout {
            width, len: text.len(), runs: vec![ShapedRun { font_id: FontId(0), glyphs }], ..Default::default()
        });
        let origin = point(px(20.), px(10.));
        FieldLayout {
            line, text: text.into(), origin,
            line_height: px(20.), width, rtl: first_strong_is_rtl(text), empty: false,
        }
    }

    #[test]
    fn hit_clamps_to_edges_and_reveal_keeps_caret_in_view() {
        let l = shaped("heart", &[0, 1, 2, 3, 4]);
        assert_eq!(l.hit(point(px(0.), px(15.))), 0);
        assert_eq!(l.hit(point(px(200.), px(15.))), 5);
        assert_eq!(l.hit(point(px(41.), px(15.))), 2);
        assert_eq!(reveal(px(0.), px(90.), px(120.), px(50.), px(2.)), px(42.));
        assert_eq!(reveal(px(42.), px(10.), px(120.), px(50.), px(2.)), px(10.));
    }

    #[test]
    fn rtl_partial_selection_caret_and_hit_match_visual_order() {
        let ltr = shaped("heart", &[0, 1, 2, 3, 4]);
        assert_eq!(selection_spans(&ltr.line, &ltr.text, ltr.width, 1..4), vec![px(10.)..px(40.)]);

        // Visual order for "اب" is ب (bytes 2..4) at x=0..10, ا (bytes 0..2) at x=10..20.
        let rtl = shaped("اب", &[2, 0]);
        assert_eq!(selection_spans(&rtl.line, &rtl.text, rtl.width, 0..2), vec![px(10.)..px(20.)]);
        assert_eq!(selection_spans(&rtl.line, &rtl.text, rtl.width, 2..4), vec![px(0.)..px(10.)]);
        assert_eq!(selection_spans(&rtl.line, &rtl.text, rtl.width, 0..4), vec![px(0.)..px(20.)]);

        assert_eq!(rtl.caret_x(0), px(40.));
        assert_eq!(rtl.caret_x(2), px(30.));
        assert_eq!(rtl.caret_x(4), px(20.));

        assert_eq!(rtl.hit(point(px(5.), px(15.))), 4);
        assert_eq!(rtl.hit(point(px(22.), px(15.))), 4);
        assert_eq!(rtl.hit(point(px(28.), px(15.))), 2);
        assert_eq!(rtl.hit(point(px(32.), px(15.))), 2);
        assert_eq!(rtl.hit(point(px(38.), px(15.))), 0);
        assert_eq!(rtl.hit(point(px(55.), px(15.))), 0);
    }
}
