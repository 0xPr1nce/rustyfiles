//! All focus is drawn. The native keyboard focus stays in the document.

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::panel;
use rf_win::winkey::ClipKey;

use super::data::Index;
use super::grid::{CELL, FOOT, GROUPS, Grid, HEAD, PAD, STRIP, TITLE};
use super::host;
use crate::glass_watch::{self, PopupGlass};
use crate::theme::Palette;
use crate::t;

fn categories() -> [(L, &'static str); GROUPS] {
    [
        (L::FaceGrinning, t!("Yüzler ve duygular")),
        (L::Users, t!("İnsanlar ve vücut")),
        (L::PawPrint, t!("Hayvanlar ve doğa")),
        (L::Coffee, t!("Yiyecek ve içecek")),
        (L::Plane, t!("Seyahat ve yerler")),
        (L::Trophy, t!("Etkinlikler")),
        (L::Lightbulb, t!("Nesneler")),
        (L::Heart, t!("Simgeler")),
        (L::Flag, t!("Bayraklar")),
    ]
}

#[derive(Clone, Copy, PartialEq)]
enum Preview {
    Cell(usize),
    Category(usize),
    Close,
}

struct Content {
    index: Arc<Index>,
    grid: Grid,
    generation: u64,
    hover: Option<Preview>,
    opening: bool,
    since: Instant,
}

pub(super) struct Panel {
    opaque: bool,
    content: Option<Content>,
    glass: Option<PopupGlass>,
    watch: Option<Task<()>>,
}

impl Panel {
    pub fn new(opaque: bool) -> Self {
        Self { opaque, content: None, glass: None, watch: None }
    }

    pub fn show(&mut self, index: Arc<Index>, grid: Grid, generation: u64, hwnd: isize, glass: bool, window: &mut Window, cx: &mut Context<Self>) {
        if glass && self.glass.is_none() {
            self.glass = Some(PopupGlass::start_dock_panel(hwnd, Palette::for_window(window).dark));
            self.watch = Some(glass_watch::watch(cx, |this: &mut Self| this.glass.as_mut()));
        }
        self.content = Some(Content { index, grid, generation, hover: None, opening: true, since: Instant::now() });
        cx.notify();
    }

    pub fn resize(&mut self, layout: super::grid::Layout, cx: &mut Context<Self>) {
        if let Some(c) = &mut self.content {
            c.grid.resize(layout);
            c.hover = None;
            cx.notify();
        }
    }

    pub fn closing(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.content.as_mut() {
            c.opening = false;
            c.since = Instant::now();
            cx.notify();
        }
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.watch = None;
        self.glass = None;
        self.content = None;
        cx.notify();
    }

    fn preview(&mut self, item: Preview, on: bool, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_mut() else { return };
        if on != (c.hover == Some(item)) {
            c.hover = on.then_some(item);
            cx.notify();
        }
    }

    fn choose(&self, id: usize, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_ref().filter(|c| c.opening) else { return };
        let generation = c.generation;
        let text = c.index.entries()[id].sequence.to_string();
        cx.defer(move |cx| host::choose(generation, text, cx));
    }

    pub fn key(&mut self, key: ClipKey, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_mut() else { return };
        let generation = c.generation;
        c.hover = None;
        match key {
            ClipKey::Esc => cx.defer(move |cx| host::dismiss(generation, cx)),
            ClipKey::Enter if !c.grid.strip => {
                let id = c.grid.ids[c.grid.selected];
                self.choose(id, cx);
            }
            _ => {
                // GPUI mirrors the cells and strip in right-to-left interfaces.
                let key = match (rf_i18n::active().is_rtl(), key) {
                    (true, ClipKey::Left) => ClipKey::Right,
                    (true, ClipKey::Right) => ClipKey::Left,
                    _ => key,
                };
                c.grid.navigate(key);
                cx.notify();
            }
        }
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(c) = &self.content else { return div().into_any_element() };
        let generation = c.generation;
        let p = Palette::for_window(window);
        let fill = if self.opaque {
            p.card_bg
        } else if let Some(glass) = &self.glass {
            glass_watch::dock_panel_fill(p.dark, glass.fallback())
        } else {
            crate::theme::popup_fill(&p).unwrap_or(p.card_bg)
        };
        let frame = panel::frame(c.since.elapsed().as_millis() as u32, c.opening, crate::settings::animations());
        if !frame.done {
            window.request_animation_frame();
        }
        let grid = &c.grid;
        let l = grid.layout;
        let groups = categories();
        let active = grid.active();
        let font = crate::snip::ui_font(cx);
        let text = 13. * crate::settings::text_scale();
        let close = div().id("emoji-close").size(px(30.)).flex().items_center().justify_center()
            .rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(p.hover)).active(move |s| s.bg(p.pressed))
            .child(Icon::new(L::X).size(px(16.)).text_color(p.text_secondary))
            .on_hover(cx.listener(|v, on: &bool, _, cx| v.preview(Preview::Close, *on, cx)))
            .on_click(cx.listener(move |_, _, _, cx| cx.defer(move |cx| host::dismiss(generation, cx))));
        let header = h_flex().w_full().h(px(HEAD)).flex_shrink_0().items_center().justify_between().pl(px(12.)).pr(px(4.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(text + 2.)).child(t!("Emoji")))
            .child(close);

        let slots = (((l.width - PAD * 2.) / 32.) as usize).min(GROUPS);
        let start = active.saturating_sub(slots / 2).min(GROUPS - slots);
        let mut strip = h_flex().w_full().h(px(STRIP)).flex_shrink_0().justify_between().items_center();
        for group in start..start + slots {
            let selected = active == group;
            let focused = selected && grid.strip;
            let mark = Preview::Category(group);
            strip = strip.child(div().id(("emoji-group", group)).size(px(32.)).flex().items_center().justify_center()
                .rounded(px(8.)).cursor_pointer()
                .when(selected, |d| d.bg(p.selection))
                .when(focused, |d| d.border_2().border_color(p.accent))
                .hover(move |s| s.bg(p.hover)).active(move |s| s.bg(p.pressed))
                .child(Icon::new(groups[group].0).size(px(17.)).text_color(if selected { p.accent } else { p.text_secondary }))
                .on_hover(cx.listener(move |v, on: &bool, _, cx| v.preview(mark, *on, cx)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(c) = &mut v.content {
                        c.grid.jump(group);
                        c.grid.strip = false;
                        c.hover = None;
                        cx.notify();
                    }
                })));
        }

        let mut viewport = div().id("emoji-grid").relative().w_full().h(px(l.viewport())).flex_shrink_0().overflow_hidden()
            .on_scroll(cx.listener(|v, ev: &ScrollEvent, _, cx| {
                if let Some(c) = &mut v.content {
                    c.grid.scroll_to(c.grid.scroll - f32::from(ev.delta.pixel_delta(px(CELL)).y));
                    c.hover = None;
                    cx.notify();
                }
            }));
        for row in &grid.rows[grid.visible()] {
            let top = row.y - grid.scroll;
            if row.heading {
                viewport = viewport.child(div().absolute().top(px(top - TITLE)).left(px(l.inset())).right(px(4.))
                    .h(px(TITLE)).flex().items_center().text_color(p.text_secondary)
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(groups[row.group].1)));
            }
            for col in 0..row.len {
                let pos = row.first + col;
                let id = grid.ids[pos];
                let selected = pos == grid.selected;
                let mark = Preview::Cell(id);
                let ring = selected && !grid.strip;
                let index = c.index.clone();
                let cell = div().id(("emoji-cell", id)).absolute().top(px(top)).left(px(l.inset() + col as f32 * CELL))
                    .size(px(CELL)).flex().items_center().justify_center().cursor_pointer().rounded(px(8.))
                    .when(selected, |d| d.bg(p.selection))
                    .when(ring, |d| d.border_2().border_color(p.accent)
                        .child(div().absolute().inset_0().rounded(px(6.)).border_1().border_color(p.card_bg)))
                    .hover(move |s| s.bg(p.hover)).active(move |s| s.bg(p.pressed))
                    .child(div().font_family("Segoe UI Emoji").text_size(px(24.)).line_height(px(32.))
                        .whitespace_nowrap().child(c.index.entries()[id].sequence.to_string()))
                    // A row scrolling under a stationary pointer must not replace the keyboard preview.
                    .on_mouse_move(cx.listener(move |v, _: &MouseMoveEvent, _, cx| v.preview(mark, true, cx)))
                    .on_hover(cx.listener(move |v, on: &bool, _, cx| {
                        if !*on {
                            v.preview(mark, false, cx);
                        }
                    }))
                    .tooltip(move |window, cx| {
                        let name = index.words(id).map_or("", |(words, _)| words.name);
                        gpui_kit::component::tooltip::Tooltip::new(name.to_owned()).build(window, cx)
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.choose(id, cx)));
                viewport = viewport.child(cell);
            }
        }
        let full = grid.rows.last().map_or(0., |r| r.y + CELL);
        if full > l.viewport() && l.inset() >= 4. {
            let thumb = (l.viewport() * l.viewport() / full).max(18.);
            let y = (l.viewport() - thumb) * grid.scroll / (full - l.viewport());
            viewport = viewport.child(div().absolute().top(px(y)).right(px(1.)).w(px(3.)).h(px(thumb))
                .rounded(px(2.)).bg(p.text_secondary.opacity(0.35)));
        }
        let current = if grid.strip { Preview::Category(active) } else { Preview::Cell(grid.ids[grid.selected]) };
        let name = match c.hover.unwrap_or(current) {
            Preview::Category(i) => groups[i].1,
            Preview::Close => t!("Kapat"),
            Preview::Cell(id) => c.index.words(id).map_or("", |(words, _)| words.name),
        };
        let footer = div().w_full().h(px(FOOT)).flex_shrink_0().px(px(12.)).border_t_1().border_color(p.divider)
            .flex().items_center().overflow_hidden().child(div().w_full().line_height(px(17.)).line_clamp(2).text_ellipsis().child(name.to_owned()));
        div().size_full().bg(fill).overflow_hidden()
            .child(v_flex().size_full().p(px(PAD)).opacity(frame.opacity).mt(px(frame.drop_px))
                .font_family(font).text_size(px(text)).text_color(p.text)
                .child(header).child(strip).child(viewport).child(footer))
            .into_any_element()
    }
}
