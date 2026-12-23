use super::{InputState, visual};
use crate::{Theme, scrollbar::Thumb, tokens::{BORDER, input, scroll}};
use gpui::{App, AvailableSpace, Bounds, ContentMask, Element, ElementId, ElementInputHandler, Entity, Font,
    GlobalElementId, Hsla, InspectorElementId, LayoutId, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, Style, TextAlign,
    TextRun, Window, WrapAffinity, WrappedLine, fill, point, relative, size};
use std::cell::OnceCell;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Text(pub Entity<InputState>);

#[derive(Clone, PartialEq)]
struct Metrics {
    font: Font,
    em: Pixels,
    line: Pixels,
    color: Hsla,
    align: TextAlign,
    scale: f32,
}

impl Metrics {
    fn read(window: &Window, cx: &App, empty: bool) -> Self {
        let style = window.text_style();
        Self {
            font: style.font(), em: style.font_size.to_pixels(window.rem_size()), line: window.line_height(),
            color: if empty { cx.global::<Theme>().text_secondary } else { style.color },
            align: if window.is_layout_rtl() { gpui::mirrored_text_align(style.text_align) } else { style.text_align },
            scale: window.scale_factor(),
        }
    }
}

struct Paragraph {
    line: WrappedLine,
    start: usize,
    y: Pixels,
    rtl: Option<Box<OnceCell<Vec<visual::Edges>>>>,
}

pub(super) struct Layout {
    metrics: Metrics,
    wrap: Option<Pixels>,
    lines: Vec<Paragraph>,
    mask: Vec<usize>,
    empty: bool,
    rows: usize,
    width: Pixels,
    view: Bounds<Pixels>,
    origin: Point<Pixels>,
}

// A bullet occupies three UTF-8 bytes. Its source may be a multi-scalar emoji.
const BULLET: &str = "•";

fn mask(text: &str) -> (SharedString, Vec<usize>) {
    let offsets: Vec<_> = text.grapheme_indices(true).map(|(i, _)| i).chain([text.len()]).collect();
    (BULLET.repeat(offsets.len() - 1).into(), offsets)
}

fn reveal(offset: Pixels, at: Pixels, extent: Pixels, viewport: Pixels, room: Pixels) -> Pixels {
    let end = (viewport - room).max(Pixels::ZERO);
    offset.min(at).max(at - end).min((extent - end).max(Pixels::ZERO)).max(Pixels::ZERO)
}

impl InputState {
    fn shape(&mut self, metrics: &Metrics, width: Pixels, window: &Window) -> &mut Layout {
        let wrap = self.rows.map(|_| width.max(BORDER));
        if !self.layout.as_ref().is_some_and(|l| &l.metrics == metrics && l.wrap == wrap) {
            let empty = self.value.text.is_empty();
            let (text, mask) = if empty { (self.placeholder.clone(), Vec::new()) }
                else if self.masked { mask(&self.value.text) } else { (self.value(), Vec::new()) };
            let run = TextRun { len: text.len(), font: metrics.font.clone(), color: metrics.color,
                background_color: None, underline: None, strikethrough: None };
            let shaped = window.text_system().shape_text(text, metrics.em, &[run], wrap, None).unwrap_or_default();
            let mut lines = Vec::with_capacity(shaped.len());
            let mut start = 0;
            let mut rows = 0usize;
            let mut widest = Pixels::ZERO;
            for line in shaped {
                let y = metrics.line * rows;
                let rtl = (!line.text.is_ascii() && visual::has_rtl(&line.text)).then(Box::default);
                rows += line.row_count();
                widest = widest.max(line.content_width());
                let len = line.len();
                lines.push(Paragraph { line, start, y, rtl });
                start += len + 1;
            }
            self.layout = Some(Layout {
                metrics: metrics.clone(), wrap, lines, mask, empty, rows, width: widest,
                view: Bounds::default(), origin: Point::default(),
            });
        }
        self.layout.as_mut().unwrap()
    }

    fn place(&mut self, bounds: Bounds<Pixels>, metrics: &Metrics, window: &Window) {
        self.shape(metrics, bounds.size.width, window);
        let l = self.layout.as_mut().unwrap();
        l.view = bounds;
        l.origin = Point::default();
        let h = metrics.line;
        let height = h * l.rows;
        if self.reveal {
            let p = l.position(self.value.head);
            self.scroll.x = reveal(self.scroll.x, p.x, l.width, bounds.size.width, input::CARET_ROOM);
            self.scroll.y = reveal(self.scroll.y, p.y, height - h, bounds.size.height, h);
            self.reveal = false;
        }
        self.scroll.y = self.scroll.y.min((height - bounds.size.height).max(Pixels::ZERO));
        if l.empty || l.width + input::CARET_ROOM <= bounds.size.width { self.scroll.x = Pixels::ZERO; }
        l.origin = bounds.origin - self.scroll;
        if self.rows.is_none() { l.origin.y += (bounds.size.height - h) / 2.; }
    }
}

impl Layout {
    fn display(&self, byte: usize) -> usize {
        if self.empty { return 0; }
        if self.mask.is_empty() { byte } else { self.mask.partition_point(|&i| i < byte) * BULLET.len() }
    }

    fn source(&self, byte: usize) -> usize {
        if self.empty { return 0; }
        if self.mask.is_empty() { byte } else { self.mask[byte / BULLET.len()] }
    }

    fn align(&self) -> TextAlign {
        if self.width > self.view.size.width { TextAlign::Left } else { self.metrics.align }
    }

    fn position(&self, byte: usize) -> Point<Pixels> {
        let i = self.display(byte);
        let ix = self.lines.partition_point(|l| l.start <= i).saturating_sub(1);
        let Some(p) = self.lines.get(ix) else { return self.origin };
        let placed = p.line.placed(self.metrics.line, self.align(), self.view.size.width);
        let mut pos = placed.position_for_index(i - p.start, WrapAffinity::Downstream).unwrap_or_default();
        if self.empty && self.metrics.align == TextAlign::Right { pos.x = self.view.size.width; }
        pos.y += p.y;
        self.origin + pos
    }

    pub(super) fn bounds(&self, r: Range<usize>) -> Bounds<Pixels> {
        let a = self.position(r.start);
        let b = self.position(r.end);
        Bounds::new(point(a.x.min(b.x), a.y), size((a.x - b.x).abs().max(BORDER), self.metrics.line))
    }

    pub(super) fn hit(&self, at: Point<Pixels>) -> usize {
        if self.empty { return 0; }
        let mut local = at - self.origin;
        let ix = self.lines.partition_point(|l| l.y <= local.y).saturating_sub(1);
        let Some(p) = self.lines.get(ix) else { return 0 };
        local.y = (local.y - p.y).clamp(Pixels::ZERO, (self.metrics.line * p.line.row_count() - BORDER).max(Pixels::ZERO));
        let placed = p.line.placed(self.metrics.line, self.align(), self.view.size.width);
        let i = placed.closest_index_for_position(local).unwrap_or_else(|i| i).min(p.line.len());
        let i = if p.line.text.is_ascii() { i } else {
            p.line.text.grapheme_indices(true).map(|(i, _)| i).chain([p.line.len()]).find(|&b| b >= i).unwrap_or(i)
        };
        self.source(p.start + i)
    }

    pub(super) fn edge(&self, head: usize, start: bool) -> usize {
        let mut p = self.position(head);
        p.x = self.origin.x + if start { Pixels::ZERO } else { self.width.max(self.view.size.width) };
        self.hit(p)
    }

    pub(super) fn vertical(&self, head: usize, goal: Option<Pixels>, key: &str) -> (usize, Pixels) {
        let mut at = self.position(head);
        let x = goal.unwrap_or(at.x - self.origin.x);
        at.x = self.origin.x + x;
        let step = if key.starts_with("page") { self.view.size.height } else { self.metrics.line };
        at.y += if key.ends_with("up") { -step } else { step };
        (self.hit(at), x)
    }

    // The frame already reserves a trailing inset. A thumb there leaves every
    // letter clickable and never changes the wrap width as the list grows.
    pub(super) fn thumb(&self, y: Pixels) -> Option<(Bounds<Pixels>, Thumb)> {
        self.wrap?;
        let track = Bounds::new(point(self.view.right(), self.view.top()), size(input::PAD_X, self.view.size.height));
        let thumb = Thumb::new(track, gpui::Axis::Vertical, self.view.size.height, self.scroll_limit(), -y, BORDER)?;
        Some((track, thumb))
    }

    pub(super) fn scroll_limit(&self) -> Pixels {
        (self.metrics.line * self.rows - self.view.size.height).max(Pixels::ZERO)
    }

    pub(super) fn bands(&self, range: Range<usize>, mut draw: impl FnMut(Bounds<Pixels>)) {
        if range.is_empty() || self.empty { return; }
        let range = self.display(range.start)..self.display(range.end);
        let h = self.metrics.line;
        for p in &self.lines {
            if p.start >= range.end { break; }
            if p.start + p.line.len() < range.start { continue; }
            let a = range.start.saturating_sub(p.start);
            let b = (range.end - p.start).min(p.line.len());
            let placed = p.line.placed(h, self.align(), self.view.size.width);
            let base = self.origin + point(Pixels::ZERO, p.y);
            if let Some(cache) = &p.rtl {
                let edges = cache.get_or_init(|| p.line.rows().map(|row| {
                    let glyphs = row.runs().flat_map(|(_, glyphs)| glyphs.iter())
                        .map(|g| (g.index, g.position.x - row.start_x()));
                    visual::Edges::new(glyphs, row.width())
                }).collect());
                for (row, (line, edges)) in p.line.rows().zip(edges).enumerate() {
                    let space = self.view.size.width - line.width();
                    let x = match self.align() {
                        TextAlign::Center => space / 2.,
                        TextAlign::Right => space,
                        TextAlign::Left => Pixels::ZERO,
                    };
                    edges.spans(a..b, |span| {
                        draw(Bounds::new(base + point(x + span.start, h * row), size(span.end - span.start, h)));
                    });
                }
            } else {
                let mut from = a;
                for to in p.line.wrap_boundaries().iter().map(|w| p.line.runs()[w.run_ix].glyphs[w.glyph_ix].index)
                    .filter(|&i| i > a && i < b).chain([b]) {
                    let left = placed.position_for_index(from, WrapAffinity::Downstream).unwrap_or_default();
                    let right = placed.position_for_index(to, WrapAffinity::Upstream).unwrap_or_default();
                    draw(Bounds::new(base + left, size((right.x - left.x).max(BORDER), h)));
                    from = to;
                }
            }
        }
    }
}

impl Element for Text {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> { None }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let state = self.0.read(cx);
        let metrics = Metrics::read(window, cx, state.value.text.is_empty());
        let Some((min, max)) = state.rows else {
            style.size.height = metrics.line.into();
            return (window.request_layout(style, None, cx), ());
        };
        let entity = self.0.clone();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.unwrap_or_else(|| match available.width {
                AvailableSpace::Definite(w) => w,
                _ => Pixels::ZERO,
            });
            let count = if min == max || width <= Pixels::ZERO { min } else {
                entity.update(cx, |s, _| s.shape(&metrics, width, window).rows.clamp(min, max))
            };
            size(width, metrics.line * count)
        });
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let metrics = Metrics::read(window, cx, self.0.read(cx).value.text.is_empty());
        self.0.update(cx, |s, _| s.place(bounds, &metrics, window));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let s = self.0.read(cx);
        window.handle_input(&s.focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let active = s.focus.is_focused(window) && window.is_window_active();
        if let Some((track, thumb)) = s.layout.as_ref().and_then(|l| l.thumb(s.scroll.y)) {
            let held = s.thumb_grab.is_some();
            let width = if held { scroll::ACTIVE } else { scroll::THUMB };
            let ink = cx.global::<Theme>().text_secondary.opacity(if held { 1. } else { scroll::REST_OPACITY });
            window.paint_quad(fill(thumb.bounds(track, width, true), ink).corner_radii(width / 2.));
        }
        if s.dragging {
            // Track outside the hit box too, so a drag can reveal the end of a long path.
            let drag = self.0.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() && ev.dragging() {
                    drag.update(cx, |s, cx| {
                        if let Some(layout) = &s.layout {
                            if let Some(grab) = s.thumb_grab {
                                if let Some((_, thumb)) = layout.thumb(s.scroll.y)
                                    && let Some(y) = thumb.offset(ev.position, grab) {
                                    s.scroll.y = -y;
                                    s.reveal = false;
                                    cx.notify();
                                }
                            } else {
                                s.move_head(layout.hit(ev.position), true, window, cx);
                            }
                        }
                    });
                }
            });
            let drag = self.0.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && ev.button == MouseButton::Left {
                    drag.update(cx, |s, cx| {
                        s.dragging = false;
                        s.thumb_grab = None;
                        cx.notify();
                    });
                }
            });
        }
        let selection = cx.global::<Theme>().selection();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.0.update(cx, |s, cx| {
                let Some(l) = &s.layout else { return };
                if active {
                    for (a, b) in s.value.carets() {
                        if a == b {
                            if s.caret_visible {
                                let mut caret = l.bounds(b..b);
                                caret.origin.x = caret.origin.x.min(bounds.right() - BORDER);
                                window.paint_quad(fill(caret, window.text_style().color));
                            }
                        } else {
                            l.bands(a.min(b)..a.max(b), |band| window.paint_quad(fill(band, selection)));
                        }
                    }
                    if let Some(c) = &s.composition {
                        l.bands(c.marked.clone(), |b| {
                            let bar = Bounds::new(point(b.left(), b.bottom() - BORDER), size(b.size.width, BORDER));
                            window.paint_quad(fill(bar, l.metrics.color));
                        });
                    }
                }
                let start = l.lines.partition_point(|p| l.origin.y + p.y <= bounds.top()).saturating_sub(1);
                for i in start..l.lines.len() {
                    let p = &l.lines[i];
                    let origin = l.origin + point(Pixels::ZERO, p.y);
                    if origin.y >= bounds.bottom() { break; }
                    let _ = p.line.paint(origin, l.metrics.line, l.align(), Some(bounds), window, cx);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn mask_offsets_follow_graphemes() {
        let (text, indices) = mask("a👩‍💻e\u{301}");
        assert_eq!(text.as_str(), "•••");
        assert_eq!(indices, [0, 1, 12, 15]);
    }

    #[test]
    fn reveal_moves_only_far_enough_to_fit_the_caret() {
        assert_eq!(reveal(px(5.), px(12.), px(50.), px(20.), px(2.)), px(5.));
        assert_eq!(reveal(px(5.), px(50.), px(50.), px(20.), px(2.)), px(32.));
        assert_eq!(reveal(px(32.), px(2.), px(50.), px(20.), px(2.)), px(2.));
    }
}
