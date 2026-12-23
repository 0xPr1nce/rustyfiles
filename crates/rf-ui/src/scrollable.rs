//! A height-limited column. Its content sets the natural height of the enclosing card.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, Bounds, Div, ElementId, Hitbox, HitboxBehavior, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce,
    ScrollHandle, StatefulInteractiveElement, Styled, TouchDragEvent, TouchPhase, Window,
    canvas, fill, point, px, size};

use crate::{Theme, motion::fade, tokens::{motion::{QUICK, SCROLL_IDLE}, radius, scroll}, v_flex};

#[derive(IntoElement)]
pub struct Vertical {
    pub id: ElementId,
    pub max_height: Pixels,
    pub content: Div,
    pub always: bool,
    pub animate: bool,
}

impl RenderOnce for Vertical {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Keep the handle and pointer state together for just the lifetime of this list.
        let state = window.with_global_id(self.id.clone(), |id, window| {
            window.with_element_state_mut::<Rc<State>, _>(id, |slot, _| {
                slot.get_or_insert_with(|| Rc::new(State {
                    auto_hide: cx.should_auto_hide_scrollbars(),
                    ..State::default()
                })).clone()
            })
        });
        let always = self.always || (cfg!(target_os = "windows") && !state.auto_hide);
        let animate = self.animate && !cx.reduce_motion();
        // Only the viewport can shrink. Otherwise the rows compress to fit the cap
        // and GPUI never sees an overflow to scroll (issue 296).
        let area = v_flex().id(self.id).min_h_0().overflow_y_scroll().restrict_scroll_to_axis()
            .track_scroll(&state.handle).child(self.content.flex_none());
        let handle = state.handle.clone();
        let bar = canvas(
            move |bounds, window, cx| {
                if window.is_inspector_picking(cx) {
                    return None;
                }
                let thumb = Thumb::new(bounds, handle.max_offset().y, handle.offset().y)?;
                Some((thumb, window.insert_hitbox(bounds, HitboxBehavior::Normal)))
            },
            move |_, bar, window, cx| {
                if let Some((thumb, hit)) = bar {
                    state.paint(thumb, hit, always, animate, window, cx);
                } else {
                    state.grab.set(None);
                    state.activity.set(Activity::default());
                }
            },
        ).absolute().right_0().top_0().bottom_0().w(scroll::TRACK);
        v_flex().relative().w_full().max_h(self.max_height).min_h_0().child(area).child(bar)
    }
}

#[derive(Clone, Copy)]
struct Thumb {
    start: Pixels,
    top: Pixels,
    length: Pixels,
    travel: Pixels,
    extent: Pixels,
}

impl Thumb {
    fn new(track: Bounds<Pixels>, extent: Pixels, offset: Pixels) -> Option<Self> {
        let height = track.size.height;
        if extent <= px(0.) || height <= scroll::INSET * 2. {
            return None;
        }
        let span = (height * (height / (height + extent))).max(scroll::MIN_LENGTH).min(height);
        let travel = height - span;
        let start = track.top() + scroll::INSET;
        let top = start + travel * (-offset / extent).clamp(0., 1.);
        Some(Self { start, top, length: span - scroll::INSET * 2., travel, extent })
    }

    fn grab(self, y: Pixels) -> Option<Pixels> {
        (self.top..=self.top + self.length).contains(&y).then_some(y - self.top)
    }

    fn offset(self, y: Pixels, grab: Pixels) -> Option<Pixels> {
        // A very short track can be entirely occupied by the minimum thumb.
        (self.travel > px(0.)).then(|| -self.extent * ((y - grab - self.start) / self.travel).clamp(0., 1.))
    }
}

#[derive(Default)]
struct State {
    handle: ScrollHandle,
    auto_hide: bool,
    grab: Cell<Option<Pixels>>,
    activity: Cell<Activity>,
    timer: Cell<bool>,
}

#[derive(Clone, Copy, Default)]
struct Activity {
    offset: Pixels,
    held: bool,
    hide_at: Option<Instant>,
    opacity: Transition,
    expansion: Transition,
}

impl Activity {
    fn visible(&mut self, offset: Pixels, held: bool, now: Instant) -> bool {
        if held {
            self.hide_at = None;
        } else if self.held || self.offset != offset {
            self.hide_at = Some(now + SCROLL_IDLE);
        } else if self.hide_at.is_some_and(|end| now >= end) {
            self.hide_at = None;
        }
        self.offset = offset;
        self.held = held;
        held || self.hide_at.is_some()
    }
}

#[derive(Clone, Copy, Default)]
struct Transition {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl Transition {
    fn sample(&mut self, on: bool, now: Instant, animate: bool) -> f32 {
        let target = if on { 1. } else { 0. };
        let value = self.since.map_or(self.to, |start| fade(self.from, self.to, now - start, QUICK, animate));
        if !animate || value == target {
            self.to = target;
            self.since = None;
            return target;
        }
        if target != self.to {
            *self = Self { from: value, to: target, since: Some(now) };
        }
        value
    }
}

impl State {
    fn paint(self: &Rc<Self>, thumb: Thumb, hit: Hitbox, always: bool, animate: bool, window: &mut Window, cx: &mut App) {
        let mut activity = self.activity.get();
        let now = Instant::now();
        let offset = self.handle.offset().y;
        let reveal_on_hover = always || cfg!(target_os = "windows") || !self.auto_hide;
        let trackable = reveal_on_hover || activity.hide_at.is_some() || activity.held || activity.opacity.since.is_some();
        let hover = trackable && hit.is_hovered(window);
        let over_thumb = hover && thumb.grab(window.mouse_position().y).is_some();
        let dragging = self.grab.get().is_some();
        let visible = activity.visible(offset, always || hover || dragging, now);
        let alpha = activity.opacity.sample(visible, now, animate && !always);
        let expansion = activity.expansion.sample(over_thumb || dragging, now, animate);
        if activity.opacity.since.is_some() || activity.expansion.since.is_some() {
            window.request_animation_frame();
        }
        self.activity.set(activity);
        if let Some(end) = activity.hide_at && !self.timer.replace(true) {
            self.wake_at_idle(end, window, cx);
        }
        if alpha > 0. {
            let width = scroll::THUMB + (scroll::ACTIVE - scroll::THUMB) * expansion;
            let origin = point(hit.bounds.right() - scroll::INSET - width, thumb.top);
            let bounds = Bounds::new(origin, size(width, thumb.length));
            let ink = cx.global::<Theme>().text_secondary;
            let opacity = scroll::REST_OPACITY + (1. - scroll::REST_OPACITY) * expansion;
            let corner = radius::PILL.min(width.min(thumb.length) / 2.);
            window.paint_quad(fill(bounds, ink.opacity(alpha * opacity)).corner_radii(corner));
        }
        let interactive = visible || alpha > 0.;
        if interactive || reveal_on_hover {
            self.listen(thumb, hit, interactive, hover, over_thumb, window);
        }
    }

    // A burst of wheel input moves the deadline without spawning a task per tick.
    fn wake_at_idle(self: &Rc<Self>, mut end: Instant, window: &Window, cx: &App) {
        let state = Rc::downgrade(self);
        let view = window.current_view();
        window.spawn(cx, async move |cx| {
            loop {
                cx.background_executor().timer(end.saturating_duration_since(Instant::now())).await;
                let Some(state) = state.upgrade() else { return };
                if let Some(next) = state.activity.get().hide_at && next > Instant::now() {
                    end = next;
                    continue;
                }
                state.timer.set(false);
                if state.activity.get().hide_at.is_some() {
                    let _ = cx.update(|_, cx| cx.notify(view));
                }
                break;
            }
        }).detach();
    }

    fn move_to(&self, thumb: Thumb, y: Pixels, grab: Pixels) -> bool {
        let Some(offset) = thumb.offset(y, grab) else { return false };
        let current = self.handle.offset();
        if current.y == offset {
            return false;
        }
        self.handle.set_offset(point(current.x, offset));
        true
    }

    fn listen(self: &Rc<Self>, thumb: Thumb, hit: Hitbox, visible: bool, hover: bool, over_thumb: bool, window: &mut Window) {
        let view = window.current_view();
        let state = self.clone();
        let track = hit.id;
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            if let Some(grab) = state.grab.get() && event.dragging() {
                if state.move_to(thumb, event.position.y, grab) {
                    cx.notify(view);
                }
                cx.stop_propagation();
                return;
            }
            let inside = track.is_hovered(window);
            if inside != hover || (inside && thumb.grab(event.position.y).is_some() != over_thumb) {
                cx.notify(view);
            }
        });
        if !visible {
            return;
        }
        let state = self.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && track.is_hovered(window) {
                if let Some(grab) = thumb.grab(event.position.y) {
                    state.grab.set(Some(grab));
                } else {
                    state.move_to(thumb, event.position.y, thumb.length / 2.);
                }
                cx.stop_propagation();
                cx.notify(view);
            }
        });
        let state = self.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && event.button == MouseButton::Left && let Some(grab) = state.grab.take() {
                state.move_to(thumb, event.position.y, grab);
                cx.notify(view);
            }
        });
        let state = self.clone();
        window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            if event.phase == TouchPhase::Started {
                if window.default_prevented() || !hit.is_hovered_at(event.start_position, window) {
                    return;
                }
                state.grab.set(thumb.grab(event.start_position.y));
            }
            let Some(grab) = state.grab.get() else { return };
            if event.phase != TouchPhase::Cancelled {
                state.move_to(thumb, event.position.y, grab);
            }
            if matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                state.grab.set(None);
            }
            window.prevent_default();
            cx.stop_propagation();
            cx.notify(view);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(50.), px(30.)), size(scroll::TRACK, px(height)))
    }

    #[test]
    fn fitting_content_has_no_track_and_a_full_thumb_cannot_reset_the_offset() {
        assert!(Thumb::new(track(240.), px(0.), px(0.)).is_none());
        assert!(Thumb::new(track(0.), px(500.), px(0.)).is_none());
        let full = Thumb::new(track(36.), px(600.), px(-300.)).unwrap();
        assert_eq!(full.offset(px(60.), px(5.)), None);
    }

    #[test]
    fn drag_preserves_the_grab_point_and_reaches_both_ends() {
        for extent in [px(240.), px(4800.)] {
            let thumb = Thumb::new(track(240.), extent, -extent / 2.).unwrap();
            let y = thumb.top + px(7.);
            let grab = thumb.grab(y).unwrap();
            assert_eq!(thumb.offset(y, grab), Some(-extent / 2.));
            assert_eq!(thumb.offset(px(-20.), grab), Some(px(0.)));
            assert_eq!(thumb.offset(px(400.), grab), Some(-extent));
            assert_eq!(thumb.offset(track(240.).center().y, thumb.length / 2.), Some(-extent / 2.));
            let last = Thumb::new(track(240.), extent, -extent).unwrap();
            assert_eq!(last.top + last.length, track(240.).bottom() - scroll::INSET);
            assert!(last.grab(track(240.).bottom()).is_none());
        }
    }

    #[test]
    fn idle_starts_after_the_last_scroll_or_release() {
        let mut activity = Activity::default();
        let now = Instant::now();
        assert!(!activity.visible(px(0.), false, now));
        assert!(activity.visible(px(-20.), false, now));
        assert!(activity.visible(px(-40.), false, now + QUICK));
        assert!(activity.visible(px(-40.), false, now + SCROLL_IDLE));
        assert!(!activity.visible(px(-40.), false, now + QUICK + SCROLL_IDLE));
        let later = now + SCROLL_IDLE * 2;
        assert!(activity.visible(px(-40.), true, later));
        assert!(activity.hide_at.is_none());
        assert!(activity.visible(px(-40.), false, later + QUICK));
        assert!(!activity.visible(px(-40.), false, later + QUICK + SCROLL_IDLE));
    }

    #[test]
    fn reversing_a_fade_is_continuous_and_disabling_motion_settles_it() {
        let mut fade = Transition::default();
        let now = Instant::now();
        assert_eq!(fade.sample(true, now, true), 0.);
        let midway = now + QUICK / 2;
        let value = fade.sample(true, midway, true);
        assert!(value > 0. && value < 1.);
        assert_eq!(fade.sample(false, midway, true), value);
        assert_eq!(fade.sample(false, midway, false), 0.);
        assert!(fade.since.is_none());
        assert_eq!(fade.sample(true, midway, false), 1.);
        assert!(fade.since.is_none());
    }
}
