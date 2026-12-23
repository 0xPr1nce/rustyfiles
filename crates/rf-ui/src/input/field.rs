use super::{InputState, Menu, keys::word_at, layout::Text};
use crate::{FluentBuilder as _, Icon, IconName, Theme, h_flex, tokens::{BORDER, icon, input, radius, space, typography}};
use gpui::{AnyElement, App, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Refineable, Render, RenderOnce, ScrollEvent, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, div};

#[derive(IntoElement)]
pub struct Input {
    state: Entity<InputState>,
    style: StyleRefinement,
    prefix: Option<AnyElement>,
    suffix: Option<AnyElement>,
    frame: bool,
    clear: Option<SharedString>,
    reveal: Option<(SharedString, SharedString)>,
    menu: Menu,
}

impl Styled for Input {
    fn style(&mut self) -> &mut StyleRefinement { &mut self.style }
}

impl Input {
    pub fn new(state: &Entity<InputState>, menu: Menu) -> Self {
        Self {
            state: state.clone(), style: StyleRefinement::default(), prefix: None, suffix: None,
            frame: true, clear: None, reveal: None, menu,
        }
    }

    pub fn appearance(mut self, frame: bool) -> Self {
        self.frame = frame;
        self
    }

    pub fn prefix(mut self, item: impl IntoElement) -> Self {
        self.prefix = Some(item.into_any_element());
        self
    }

    pub fn suffix(mut self, item: impl IntoElement) -> Self {
        self.suffix = Some(item.into_any_element());
        self
    }

    pub fn clear_button(mut self, label: impl Into<SharedString>) -> Self {
        self.clear = Some(label.into());
        self
    }

    pub fn mask_toggle(mut self, show: impl Into<SharedString>, hide: impl Into<SharedString>) -> Self {
        self.reveal = Some((show.into(), hide.into()));
        self
    }
}

impl RenderOnce for Input {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let s = state.read(cx);
        let multi = s.rows.is_some();
        let focused = s.focus.is_focused(window);
        let theme = cx.global::<Theme>();
        let mut frame = h_flex().id(("field", state.entity_id())).w_full().min_w_0()
            .gap(space::BADGE_X).line_height(input::LINE).text_size(typography::BODY.size)
            .font_family(theme.font_family.clone()).text_color(theme.text).cursor_text()
            .px(input::FIELD_X).py(input::FIELD_Y)
            .when(!multi, |d| d.h(input::FIELD_HEIGHT))
            .when(self.frame, |d| d.rounded(radius::SMALL).bg(theme.card).border(BORDER)
                .border_color(if focused { theme.accent } else { theme.border })
                .when(!focused, |d| d.hover(|d| d.border_color(theme.text_secondary))))
            .children(self.prefix)
            .child(state.clone());
        frame.style().refine(&self.style);

        let button = if let Some((show, hide)) = self.reveal {
            Some(if s.masked { (IconName::Eye, show, false) } else { (IconName::EyeOff, hide, false) })
        } else {
            self.clear.filter(|_| !s.value.text.is_empty()).map(|label| (IconName::CircleX, label, true))
        };
        if let Some((name, label, clear)) = button {
            let input = state.clone();
            let hover = theme.text.opacity(input::HOVER);
            let pressed = theme.text.opacity(input::PRESS);
            frame = frame.child(h_flex().id("field-button").role(gpui::Role::Button).aria_label(label)
                .size(input::BUTTON).flex_shrink_0().justify_center().rounded(radius::SMALL).cursor_pointer()
                .hover(move |d| d.bg(hover)).active(move |d| d.bg(pressed))
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(move |_, window, cx| {
                    input.update(cx, |s, cx| {
                        s.focus(window, cx);
                        if clear {
                            s.edit(0..s.value.text.len(), "", false, window, cx);
                        } else {
                            s.masked = !s.masked;
                            s.changed(window, cx);
                        }
                    });
                    cx.stop_propagation();
                })
                .child(Icon::new(name).size(icon::SM).text_color(theme.text_secondary)));
        }
        let mouse = state.clone();
        let menu = self.menu;
        frame.children(self.suffix)
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                mouse.update(cx, |s, cx| s.press(ev, window, cx));
                cx.stop_propagation();
            })
            .when(s.menu_enabled, |d| d
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Right, move |ev, window, cx| {
                    // Dismissing the menu should give the keyboard back to this field.
                    state.read(cx).focus.clone().focus(window, cx);
                    menu(&state, ev.position, window, cx);
                    cx.stop_propagation();
                }))
    }
}

impl InputState {
    fn press(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        window.request_virtual_keyboard();
        self.thumb_grab = None;
        let Some(l) = &self.layout else { return };
        if let Some((track, thumb)) = l.thumb(self.scroll.y)
            && track.contains(&ev.position) {
            self.thumb_grab = thumb.grab(ev.position);
            self.dragging = self.thumb_grab.is_some();
            if !self.dragging {
                let page = if ev.position.y < thumb.bounds(track, crate::tokens::scroll::THUMB, true).top() {
                    -track.size.height
                } else { track.size.height };
                self.scroll.y = (self.scroll.y + page).clamp(Pixels::ZERO, l.scroll_limit());
                self.reveal = false;
            }
            cx.notify();
            return;
        }
        let at = l.hit(ev.position);
        if ev.modifiers.alt && self.rows.is_some() {
            self.add_carets(Some(at), false, window, cx);
            return;
        }
        match ev.click_count {
            1 => self.move_head(at, ev.modifiers.shift, window, cx),
            2 => {
                let r = if self.masked { 0..self.value.text.len() } else { word_at(&self.value.text, at) };
                self.set_selected_range(r, cx);
                window.notify_text_selection_changed(&self.focus);
            }
            _ => self.select_all(window, cx),
        }
        self.dragging = true;
    }
}

impl Render for InputState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = div().id("editor").flex_1().min_w_0()
            .key_context("Input RfField").track_focus(&self.focus)
            .on_action(cx.listener(Self::command))
            .when(self.rows.is_some(), |d| d.on_scroll(cx.listener(|s, ev: &ScrollEvent, window, cx| {
                let Some(l) = &s.layout else { return };
                let delta = ev.delta.pixel_delta(window.line_height()).y;
                let y = (s.scroll.y - delta).clamp(Pixels::ZERO, l.scroll_limit());
                if y != s.scroll.y {
                    s.scroll.y = y;
                    s.reveal = false;
                    cx.notify();
                    cx.stop_propagation();
                }
            })))
            .child(Text(cx.entity()));
        self.accessible(field, window, cx)
    }
}
