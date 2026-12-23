//! All focus is drawn. The native keyboard focus stays in the document.

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::panel;
use rf_win::winkey::ClipKey;
use rf_win::inputlang::search::{Layout as Keyboard, Stroke};
use super::query::Query;

use super::data::Index;
use super::grid::{CELL, FOOT, GROUPS, Grid, HEAD, PAD, SEARCH, STRIP, TITLE};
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
    Clear,
    Empty,
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Field,
    Action,
    Grid,
}

impl Focus {
    fn cycle(self, back: bool, cells: bool) -> Self {
        use Focus::*;
        match (self, back) {
            (Field, false) | (Grid, true) => Action,
            (Action, true) | (Grid, false) => Field,
            (Field, true) if !cells => Action,
            (Action, false) if !cells => Field,
            _ => Grid,
        }
    }
}

struct Content {
    index: Arc<Index>,
    grid: Grid,
    browse: Option<Grid>,
    focus: Focus,
    keyboard: Keyboard,
    query: Query,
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

    pub fn show(&mut self, index: Arc<Index>, grid: Grid, keyboard: Keyboard, generation: u64, hwnd: isize, glass: bool, window: &mut Window, cx: &mut Context<Self>) {
        if glass && self.glass.is_none() {
            self.glass = Some(PopupGlass::start_dock_panel(hwnd, Palette::for_window(window).dark));
            self.watch = Some(glass_watch::watch(cx, |this: &mut Self| this.glass.as_mut()));
        }
        self.content = Some(Content {
            index, grid, generation, keyboard, browse: None, query: Query::default(), focus: Focus::Field,
            hover: None, opening: true, since: Instant::now(),
        });
        cx.notify();
    }

    pub fn resize(&mut self, layout: super::grid::Layout, cx: &mut Context<Self>) {
        if let Some(c) = &mut self.content {
            c.grid.resize(layout);
            if let Some(browse) = &mut c.browse {
                browse.resize(layout);
            }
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

    fn clear(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_mut() else { return };
        c.query.text.clear();
        c.query.accent = None;
        self.edited(cx);
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_mut() else { return };
        c.focus = Focus::Field;
        c.hover = None;
        c.query.edited();
        c.grid.strip = false;
        if c.query.text.is_empty() {
            if let Some(grid) = c.browse.take() {
                c.grid = grid;
            }
        } else {
            // Remove the previous choices before the next frame, including their mouse targets.
            let empty = Grid::results(c.grid.layout, Vec::new());
            let old = std::mem::replace(&mut c.grid, empty);
            c.browse.get_or_insert(old);
            if !c.query.running {
                self.scan(cx);
            }
        }
        cx.notify();
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_mut() else { return };
        let (generation, revision) = (c.generation, c.query.revision);
        let (index, query) = (c.index.clone(), c.query.text.clone());
        c.query.running = true;
        cx.spawn(async move |this, cx| {
            let ids = cx.background_executor().spawn(async move { super::search::find(&index, &query) }).await;
            let _ = this.update(cx, |panel, cx| {
                let Some(c) = panel.content.as_mut() else { return };
                if !c.opening || generation != c.generation || c.index.code != rf_i18n::active().code() {
                    return;
                }
                c.query.running = false;
                if !c.query.accepts(revision) {
                    // Only the newest edit needs another scan, however many arrived during this one.
                    if !c.query.text.is_empty() {
                        panel.scan(cx);
                    }
                    return;
                }
                c.grid = Grid::results(c.grid.layout, ids);
                for key in std::mem::take(&mut c.query.waiting) {
                    panel.navigate(key, cx);
                    if key == ClipKey::Enter {
                        break;
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    pub fn input(&mut self, keyboard: Keyboard, stroke: Stroke, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_mut().filter(|c| c.opening) else { return };
        if c.keyboard != keyboard {
            c.query.accent = None;
            c.keyboard = keyboard;
        }
        c.hover = None;
        let generation = c.generation;
        match stroke {
            Stroke::Ignore => {}
            Stroke::Dead(accent) => {
                c.focus = Focus::Field;
                c.grid.strip = false;
                if let Some(previous) = c.query.accent.replace(accent) {
                    c.query.text.push(previous);
                    self.edited(cx);
                }
            }
            Stroke::Text(text) => {
                c.query.append(&text);
                self.edited(cx);
            }
            Stroke::Backspace => {
                if c.query.backspace() {
                    self.edited(cx);
                }
            }
            Stroke::Nav(ClipKey::Esc) => {
                if c.query.text.is_empty() && c.query.accent.is_none() {
                    cx.defer(move |cx| host::dismiss(generation, cx));
                } else {
                    self.clear(cx);
                }
            }
            Stroke::Nav(ClipKey::Tab) | Stroke::BackTab => {
                c.query.accent = None;
                c.focus = c.focus.cycle(matches!(stroke, Stroke::BackTab), !c.grid.ids.is_empty());
                c.grid.strip = c.focus == Focus::Action && c.browse.is_none();
            }
            Stroke::Nav(ClipKey::Enter) if c.focus == Focus::Action && c.browse.is_some() => self.clear(cx),
            Stroke::Nav(key) => {
                c.query.accent = None;
                if c.query.running && c.browse.is_some() {
                    c.query.waiting.push(key);
                } else {
                    self.navigate(key, cx);
                }
            }
        }
        cx.notify();
    }

    fn navigate(&mut self, key: ClipKey, cx: &mut Context<Self>) {
        let Some(c) = self.content.as_mut() else { return };
        if c.grid.ids.is_empty() {
            return;
        }
        if key == ClipKey::Enter && !c.grid.strip {
            let id = c.grid.ids[c.grid.selected];
            self.choose(id, cx);
            return;
        }
        let key = match (rf_i18n::active().is_rtl(), key) {
            (true, ClipKey::Left) => ClipKey::Right,
            (true, ClipKey::Right) => ClipKey::Left,
            _ => key,
        };
        c.grid.navigate(key);
        c.focus = if c.grid.strip { Focus::Action } else { Focus::Grid };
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

        let searching = c.browse.is_some();
        let typing = c.focus == Focus::Field;
        let revision = c.query.revision;
        let mut field = h_flex().id("emoji-field").w_full().h(px(32.)).items_center().pl(px(10.)).pr(px(2.))
            .gap(px(8.)).bg(p.address_bg).rounded(px(8.)).border_1().border_color(if typing { p.accent } else { p.border })
            .on_mouse_down(MouseButton::Left, cx.listener(|v, _, _, cx| {
                if let Some(c) = &mut v.content {
                    c.focus = Focus::Field;
                    c.grid.strip = false;
                    c.hover = None;
                    cx.notify();
                }
            }))
            .child(Icon::new(L::Search).size(px(16.)).text_color(if typing { p.accent } else { p.text_secondary }));
        let mut line = h_flex().flex_1().min_w_0().items_center().overflow_hidden().whitespace_nowrap();
        let caret = div().w(px(1.)).h(px(16.)).flex_none().bg(p.accent);
        if !searching && c.query.accent.is_none() {
            let prompt = if c.keyboard.ime { t!("Doğrudan yazın veya İngilizce arayın") } else { t!("Emoji ara") };
            line = line.when(typing, |d| d.child(caret))
                .child(div().truncate().text_color(p.text_secondary).child(prompt));
        } else {
            // A right-aligned inner row grows from the left until its text overflows the field.
            let mut value = c.query.text.clone();
            if let Some(accent) = c.query.accent {
                value.push(accent);
            }
            line = line.child(h_flex().min_w_0().justify_end().items_center().overflow_hidden()
                .child(div().flex_none().child(value)).when(typing, |d| d.child(caret)));
        }
        field = field.child(line);
        if searching {
            field = field.child(div().id("emoji-clear").size(px(28.)).flex_none().flex().items_center().justify_center()
                .rounded(px(6.)).cursor_pointer().hover(move |s| s.bg(p.hover)).active(move |s| s.bg(p.pressed))
                .when(c.focus == Focus::Action, |d| d.border_2().border_color(p.accent))
                .child(Icon::new(L::X).size(px(14.)).text_color(p.text_secondary))
                .on_hover(cx.listener(|v, on: &bool, _, cx| v.preview(Preview::Clear, *on, cx)))
                .on_click(cx.listener(|v, _, _, cx| v.clear(cx))));
        }
        let search = h_flex().w_full().h(px(SEARCH)).flex_none().items_center().px(px(4.)).child(field);

        let slots = if searching { 0 } else { (((l.width - PAD * 2.) / 32.) as usize).min(GROUPS) };
        let start = active.saturating_sub(slots / 2).min(GROUPS - slots);
        let mut strip = h_flex().w_full().h(px(STRIP)).flex_shrink_0().justify_between().items_center();
        if searching {
            let status = if c.query.running { t!("Emoji aranıyor…").to_owned() } else {
                format!("{} {}", t!("Sonuçlar:"), grid.ids.len())
            };
            strip = strip.px(px(12.)).text_color(p.text_secondary)
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(status))
                .when(l.width > 280., |d| d.child(div().truncate().child(t!("Esc ile temizle"))));
        }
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
                    if let Some(c) = v.content.as_mut().filter(|c| c.browse.is_none()) {
                        c.focus = Focus::Grid;
                        c.query.accent = None;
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
        if searching && !c.query.running && grid.ids.is_empty() {
            viewport = viewport.child(v_flex().size_full().items_center().justify_center().gap(px(8.)).px(px(12.))
                .when(l.viewport() > 116., |d| d.child(Icon::new(L::SearchSlash).size(px(24.)).text_color(p.text_secondary)))
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(t!("Emoji bulunamadı")))
                .when(l.viewport() > 76., |d| d.child(div().text_center().text_color(p.text_secondary)
                    .child(t!("Daha kısa bir sözcük veya İngilizce deneyin.")))));
        }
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
                let ring = selected && c.focus == Focus::Grid;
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
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.content.as_ref().is_some_and(|c| c.generation == generation && c.query.revision == revision) {
                            v.choose(id, cx);
                        }
                    }));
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
        let current = if grid.strip {
            Preview::Category(active)
        } else if searching && c.focus == Focus::Action {
            Preview::Clear
        } else {
            grid.ids.get(grid.selected).copied().map_or(Preview::Empty, Preview::Cell)
        };
        let name = match c.hover.unwrap_or(current) {
            Preview::Category(i) => groups[i].1,
            Preview::Close => t!("Kapat"),
            Preview::Clear => t!("Emoji aramasını temizle"),
            Preview::Empty => "",
            Preview::Cell(id) => c.index.words(id).map_or("", |(words, _)| words.name),
        };
        let footer = div().w_full().h(px(FOOT)).flex_shrink_0().px(px(12.)).border_t_1().border_color(p.divider)
            .flex().items_center().overflow_hidden();
        let footer = if searching && !c.query.running && grid.ids.is_empty() {
            footer.id("emoji-reset").justify_center().cursor_pointer().rounded(px(8.))
                .hover(move |s| s.bg(p.hover)).active(move |s| s.bg(p.pressed))
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(t!("Emoji aramasını temizle")))
                .on_click(cx.listener(|v, _, _, cx| v.clear(cx))).into_any_element()
        } else {
            footer.child(div().w_full().line_height(px(17.)).line_clamp(2).text_ellipsis().child(name.to_owned())).into_any_element()
        };
        div().size_full().bg(fill).overflow_hidden()
            .child(v_flex().size_full().p(px(PAD)).opacity(frame.opacity).mt(px(frame.drop_px))
                .font_family(font).text_size(px(text)).text_color(p.text)
                .child(header).child(search).child(strip).child(viewport).child(footer))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Focus::*;

    #[test]
    fn tab_and_shift_tab_skip_a_grid_without_choices() {
        assert!(Field.cycle(false, true) == Action);
        assert!(Action.cycle(false, true) == Grid);
        assert!(Grid.cycle(false, true) == Field);
        assert!(Field.cycle(true, true) == Grid);
        assert!(Grid.cycle(true, true) == Action);
        assert!(Action.cycle(true, true) == Field);
        assert!(Action.cycle(false, false) == Field);
        assert!(Field.cycle(true, false) == Action);
    }
}
