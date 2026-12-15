//! The overlay window of one monitor: the frozen picture of that monitor, dimmed, with the clear rectangle of the drag (or of the
//! window or the monitor under the pointer) cut out of the dim, an edge in the system accent (with a white hairline outside it) and its size in pixels beside it in a dark pill.
//!
//! The view only feeds events into the shared model and draws what the model says; every decision is `rf_win::snip::model`'s. The
//! picture is drawn once, full size, and the dim is laid over it as strips around the clear rectangle (`plan::dim_strips`), so nothing
//! is drawn twice and nothing is clipped with tricks.

use std::sync::Arc;

use gpui_kit::*;
use rf_core::desktop::geom::Rect;
use rf_win::snip::geom::{self, Pt};
use rf_win::snip::model::{self, Outcome};

use super::{State, plan};

/// How dark the dim is: black at this opacity over the frozen picture.
const DIM: f32 = 0.42;

pub struct OverlayView {
    ix: usize,
    state: Entity<State>,
    image: Arc<RenderImage>,
    /// The last pointer position handed to the model (device px): a move of less than a pixel is not news.
    last: Option<Pt>,
    /// Where the pointer is over this overlay (window px), for the drawn cross; `None` while it is over another monitor.
    pointer: Option<Point<Pixels>>,
    _sub: Subscription,
}

impl OverlayView {
    pub fn new(ix: usize, state: Entity<State>, image: Arc<RenderImage>, cx: &mut Context<Self>) -> Self {
        // every overlay redraws when the model changes (a drag that began on another monitor shows here too)
        let sub = cx.observe(&state, |_, _, cx| cx.notify());
        OverlayView { ix, state, image, last: None, pointer: None, _sub: sub }
    }

    /// The window is going: its picture leaves the toolkit's atlas now (a screen is tens of megabytes).
    pub fn release_picture(&mut self, window: &mut Window) {
        let _ = window.drop_image(self.image.clone());
    }

    fn to_screen(&self, pos: Point<Pixels>, cx: &App) -> Pt {
        let m = self.state.read(cx).model.monitors()[self.ix];
        geom::to_screen(&m, (f32::from(pos.x), f32::from(pos.y)))
    }

    fn moved(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        if self.pointer != Some(pos) {
            self.pointer = Some(pos);
            cx.notify();
        }
        let p = self.to_screen(pos, cx);
        if self.last == Some(p) {
            return;
        }
        self.last = Some(p);
        self.state.update(cx, |s, cx| {
            s.model.pointer_moved(p);
            cx.notify();
        });
    }

    fn pressed(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let p = self.to_screen(pos, cx);
        self.last = Some(p);
        self.state.update(cx, |s, cx| {
            s.model.press(p);
            cx.notify();
        });
    }

    fn released(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let p = self.to_screen(pos, cx);
        self.last = Some(p);
        let outcome = self.state.update(cx, |s, cx| {
            let o = s.model.release(p);
            cx.notify();
            o
        });
        // (windows are closed from outside the handler of one of their own events)
        match outcome {
            Outcome::Take(region) => cx.defer(move |cx| super::take(region, cx)),
            Outcome::Cancel => cx.defer(super::cancel),
            Outcome::Pending => {}
        }
    }

    fn cancelled(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |s, _| {
            s.model.cancel();
        });
        cx.defer(super::cancel);
    }
}

/// The accent as a toolkit colour.
fn accent() -> Hsla {
    rgb(rf_win::accent::color()).into()
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let (m, target, limit, mode) = {
            let st = self.state.read(cx);
            (st.model.monitors()[self.ix], st.model.highlight(), st.model.limit(), st.model.mode())
        };
        let hole = target.map(|r| geom::to_local(&m, r));
        let dim: Hsla = hsla(0.0, 0.0, 0.0, DIM);

        let mut root = div()
            .id(("snip-overlay", self.ix))
            .relative()
            .size_full()
            .font_family(super::ui_font(cx))
            .overflow_hidden()
            .bg(black())
            .cursor_crosshair()
            .child(img(self.image.clone()).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill));
        for (x, y, sw, sh) in plan::dim_strips(w, h, hole) {
            root = root.child(div().absolute().left(px(x)).top(px(y)).w(px(sw)).h(px(sh)).bg(dim));
        }
        if let Some((x, y, hw, hh)) = hole.and_then(|r| plan::clip_to(r, w, h)) {
            // The edge: a hairline of white just outside the clear part and the accent just inside it, so it reads on a dark picture
            // (the white) and on a white one (the accent) alike. In the window mode (it points at a thing) the accent is thicker and
            // the clear part gets a faint wash of the accent; around a region the inside stays as clean as the picture.
            let window_mode = mode == model::Mode::Window;
            let acc = accent();
            let mut wash = acc;
            wash.a = 0.14;
            root = root.child(div().absolute().left(px(x - 1.0)).top(px(y - 1.0)).w(px(hw + 2.0)).h(px(hh + 2.0)).border_1().border_color(hsla(0.0, 0.0, 1.0, 0.85)));
            let edge = div().absolute().left(px(x)).top(px(y)).w(px(hw)).h(px(hh)).border_color(acc);
            root = root.child(if window_mode { edge.border_4().bg(wash) } else { edge.border_2() });
        }
        if let Some(r) = target {
            // the label goes to the overlay that holds its corner
            let text = plan::size_text(r.width(), r.height());
            let lw = (plan::label_width(text.chars().count()) * m.scale).round() as i32;
            let lh = (plan::LABEL_H * m.scale).round() as i32;
            let at = model::label_place(r, (lw, lh), &limit);
            if self.state.read(cx).model.monitors().get(self.ix).is_some_and(|mm| mm.rect.contains(at.0, at.1)) {
                let (lx, ly, ..) = geom::to_local(&m, Rect::new(at.0, at.1, at.0 + 1, at.1 + 1));
                root = root.child(
                    div()
                        .absolute()
                        .left(px(lx))
                        .top(px(ly))
                        .h(px(plan::LABEL_H))
                        .w(px(plan::label_width(text.chars().count())))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(crate::theme::RADIUS_SM)
                        .border_1()
                        .border_color(hsla(0.0, 0.0, 1.0, 0.16))
                        .bg(hsla(0.0, 0.0, 0.06, 0.84))
                        .text_color(hsla(0.0, 0.0, 1.0, 0.96))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(text),
                );
            }
        }
        if let Some(at) = self.pointer {
            root = root.children(cross_at(at));
        }
        root.on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.moved(ev.position, cx)))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered && this.pointer.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.pressed(ev.position, cx);
                }),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, _, cx| this.cancelled(cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, ev: &MouseUpEvent, _, cx| this.released(ev.position, cx)))
            // (a drag is delivered to the window it began in, also when the button comes up beyond its edge)
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, ev: &MouseUpEvent, _, cx| this.released(ev.position, cx)))
    }
}

/// Half the length of the drawn cross's arms, window px.
const CROSS_ARM: f32 = 11.0;

/// A cross drawn at the pointer: a white line with a dark edge on both sides. Windows' own cross cursor inverts what is under it, and
/// over the frozen picture of the screen it did not show on white (a user, 2026-12-14: "on white parts of the background the cross is
/// not visible"); this one shows on any colour, and lies over the system's cross where that one does show.
fn cross_at(at: Point<Pixels>) -> Vec<Div> {
    let (x, y) = (f32::from(at.x).round(), f32::from(at.y).round());
    let edge = hsla(0.0, 0.0, 0.0, 0.65);
    let line = hsla(0.0, 0.0, 1.0, 0.95);
    let bar = |left: f32, top: f32, w: f32, h: f32, c: Hsla| div().absolute().left(px(left)).top(px(top)).w(px(w)).h(px(h)).bg(c);
    let a = CROSS_ARM;
    vec![
        bar(x - a - 1.0, y - 1.0, 2.0 * a + 3.0, 3.0, edge),
        bar(x - 1.0, y - a - 1.0, 3.0, 2.0 * a + 3.0, edge),
        bar(x - a, y, 2.0 * a + 1.0, 1.0, line),
        bar(x, y - a, 1.0, 2.0 * a + 1.0, line),
    ]
}
