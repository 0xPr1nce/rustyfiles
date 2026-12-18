//! Our own clipboard history panel (Win+V in shell mode, a Settings switch, off by default). Design: notes/design/2026-12-18-clip-panel.md.
//!
//! What it is: a listener thread (`rf_win::cliphist::listener`) keeps what is copied in a bounded list in MEMORY (`rf_core::cliphist`,
//! which also decides what is never kept: programs that ask not to be recorded, our own paste). Win+V, which the keyboard layer already
//! takes in shell mode, opens a small panel next to the text cursor. The panel never takes the foreground: the program the entry is
//! pasted into keeps it, and the layer takes the arrows, Enter, Esc and Delete only while the panel is open (`Posted::ClipKey`).
//! Choosing an entry writes it to the clipboard and sends one Ctrl+V (`rf_win::cliphist::paste`).
//!
//! NOT SEEN ON A SCREEN YET: that a click on the pop-up leaves the foreground where it was (`make_no_activate`), where the caret is
//! found in each program, the look on glass. Everything that can be decided without a window is a pure function below, with a test.
//! Not in this slice: typing to filter, the emoji tab, pictures drawn in the rows.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use parking_lot::Mutex;
use rf_core::cliphist::{Entry, Kept, Limits, Store};
use rf_win::cliphist::listener::{self, Listener};
use rf_win::cliphist::paste::{self, PasteResult};
use rf_win::cliphist::caret;
use rf_win::dock::layout::Rect;
use rf_win::winkey::ClipKey;

use crate::dock::look::Palette;
use crate::glass_watch::{self, PopupGlass};
use crate::settings::Settings;
use crate::t;

/// Logical px, at the monitor's scale.
const WIDTH: f32 = 360.0;
const HEAD_H: f32 = 40.0;
const ROW_H: f32 = 44.0;
const PAD: f32 = 8.0;
const EMPTY_H: f32 = 56.0;
const NOTE_H: f32 = 56.0;
/// Rows shown at once; the list moves under the selection when there are more.
const MAX_ROWS: usize = 8;
/// How long the one-line note stays.
const NOTE_FOR: Duration = Duration::from_secs(3);

// ---------------------------------------------------------------- pure parts

/// The panel's height for this many entries.
pub fn height_for(entries: usize) -> f32 {
    let body = if entries == 0 { EMPTY_H } else { entries.min(MAX_ROWS) as f32 * ROW_H };
    HEAD_H + body + 2.0 * PAD
}

/// The selection after a key, in a list of `len` entries (`len` > 0). Up and Down stop at the ends; a page is `MAX_ROWS` rows.
pub fn move_selection(selected: usize, len: usize, key: ClipKey) -> usize {
    if len == 0 {
        return 0;
    }
    let last = len - 1;
    match key {
        ClipKey::Up => selected.saturating_sub(1),
        ClipKey::Down => (selected + 1).min(last),
        ClipKey::Home => 0,
        ClipKey::End => last,
        ClipKey::PageUp => selected.saturating_sub(MAX_ROWS),
        ClipKey::PageDown => (selected + MAX_ROWS).min(last),
        ClipKey::Enter | ClipKey::Esc | ClipKey::Delete => selected.min(last),
    }
}

/// The rows to draw, `start..end`, so that the selected one is among them and the list does not move more than it must.
pub fn visible_rows(selected: usize, len: usize) -> (usize, usize) {
    if len <= MAX_ROWS {
        return (0, len);
    }
    let start = selected.saturating_sub(MAX_ROWS - 1).min(len - MAX_ROWS);
    // (the selected row is the last one shown when moving down, the first when moving up from far below: this keeps it in view either way)
    (start, start + MAX_ROWS)
}

/// What a row says about an entry, before it is turned into words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    Text(String),
    File(String),
    Files(usize),
    Image(Option<(u32, u32)>),
}

/// The row's content for an entry: the first non-empty line of a text with its blanks folded (at most 120 characters), a file's name
/// or how many files, a picture's size.
pub fn preview(kept: &Kept) -> Preview {
    match kept {
        Kept::Text(s) => {
            let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            let folded = line.split_whitespace().collect::<Vec<_>>().join(" ");
            Preview::Text(folded.chars().take(120).collect())
        }
        Kept::Files { paths, .. } if paths.len() == 1 => {
            Preview::File(paths[0].file_name().map_or_else(|| paths[0].display().to_string(), |n| n.to_string_lossy().into_owned()))
        }
        Kept::Files { paths, .. } => Preview::Files(paths.len()),
        Kept::Image { png_or_dib, is_png } => Preview::Image(image_size(png_or_dib, *is_png)),
    }
}

/// A picture's width and height from the head of its bytes: the PNG's IHDR, or the bitmap's info header.
pub fn image_size(bytes: &[u8], is_png: bool) -> Option<(u32, u32)> {
    if is_png {
        if bytes.len() < 24 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
            return None;
        }
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if bytes.len() < 12 {
        return None;
    }
    let w = i32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let h = i32::from_le_bytes(bytes[8..12].try_into().ok()?);
    // (a positive height is bottom-up, a negative one top-down: the picture is as tall either way)
    Some((w.unsigned_abs(), h.unsigned_abs()))
}

/// What a refused paste tells the user, or `None` when nothing needs saying (it was sent, or it failed without a cause to name).
pub fn note_for(result: PasteResult) -> Option<&'static str> {
    match result {
        PasteResult::TargetElevated => Some("elevated"),
        PasteResult::NotForeground | PasteResult::KeysHeld => Some("copied"),
        PasteResult::Sent | PasteResult::Failed => None,
    }
}

// ---------------------------------------------------------------- state

fn history() -> &'static Mutex<Store> {
    static H: OnceLock<Mutex<Store>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(Store::new(Limits::default())))
}

static LISTENER: Mutex<Option<Arc<Listener>>> = Mutex::new(None);
static OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Closed,
    /// The list is up and the layer takes its keys.
    List,
    /// A one-line note is up (a paste could not be sent); no keys are taken.
    Note,
}

/// The panel's window and what it shows. Everything the view draws is here, so a key or a click changes this and asks the window to
/// draw again.
struct ClipWin {
    handle: WindowHandle<ClipPanel>,
    hwnd: isize,
    mode: Mode,
    /// The window that had the foreground when the panel opened: where the entry is pasted.
    target: isize,
    /// Where the panel stands (device px).
    rect: Rect,
    selected: usize,
    note: Option<(&'static str, Instant)>,
}

impl Global for ClipWin {}

fn is_list_open(cx: &App) -> bool {
    cx.try_global::<ClipWin>().is_some_and(|w| w.mode == Mode::List)
}

/// Starts or stops the listener to match the settings: it runs only while the panel can open (shell mode with the Windows key switch,
/// and the panel's own switch). Turning it off wipes the history.
pub fn sync(cx: &mut App) {
    let want = cx.try_global::<Settings>().is_some_and(|s| s.shell_clip_panel && crate::shell::keylayer::combos_wanted(s.shell_win_key, crate::shell::live::current()));
    let running = LISTENER.lock().is_some();
    if want && !running {
        match listener::start(|kept| {
            history().lock().add(kept, now_ms());
        }) {
            Ok(l) => *LISTENER.lock() = Some(Arc::new(l)),
            Err(e) => log::warn!("clipboard history: the listener could not start: {e:#}"),
        }
    } else if !want && running {
        let l = LISTENER.lock().take();
        close(cx);
        if let Some(l) = l {
            l.stop();
        }
        history().lock().clear(false);
    }
}

/// Win+V: opens the panel, or closes it when it is open. False when it cannot open (no listener), so that Windows' panel is asked for.
pub fn toggle(cx: &mut App) -> bool {
    if LISTENER.lock().is_none() {
        return false;
    }
    if is_list_open(cx) {
        close(cx);
        return true;
    }
    if OPENING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return true;
    }
    let target = rf_win::window::foreground();
    cx.spawn(async move |cx| {
        // (UI Automation may take its budget: off the UI thread)
        let anchor = cx.background_executor().spawn(async move { caret::find_anchor(target) }).await;
        cx.update(|cx| {
            show(target, anchor, cx);
            OPENING.store(false, std::sync::atomic::Ordering::Release);
        });
    })
    .detach();
    true
}

fn show(target: isize, anchor: caret::Anchor, cx: &mut App) {
    let len = history().lock().len();
    let (scale, work) = caret::monitor_at(anchor.rect.0, anchor.rect.3).unwrap_or((1.0, (0, 0, 1920, 1080)));
    let (w, h) = ((WIDTH * scale).round() as i32, (height_for(len) * scale).round() as i32);
    let (x, y) = caret::place(&anchor, (w, h), work);
    let rect = Rect::from_xywh(x, y, w, h);
    let Some((handle, hwnd)) = ensure_window(rect, scale, cx) else { return };
    if !rf_win::dock::panel::show_at(hwnd, rect) {
        log::warn!("clipboard history: the panel could not be shown");
        return;
    }
    // (never `bring_to_front`: the program the entry goes into keeps the keyboard)
    cx.set_global(ClipWin { handle, hwnd, mode: Mode::List, target, rect, selected: 0, note: None });
    let _ = handle.update(cx, |v, window, cx| v.on_shown(window, cx));
    crate::shell::keylayer::set_clip_open(cx, true);
}

fn ensure_window(near: Rect, scale: f32, cx: &mut App) -> Option<(WindowHandle<ClipPanel>, isize)> {
    if let Some(w) = cx.try_global::<ClipWin>() {
        return Some((w.handle, w.hwnd));
    }
    let handle = crate::dock::popup_win::open_hidden((WIDTH, height_for(0)), None, near, scale, |cx| close(cx), |window, cx| ClipPanel::new(window, cx), cx)?;
    let hwnd = handle.update(cx, |_, window, _| crate::look::window::hwnd_of(window)).ok()?;
    if hwnd == 0 {
        return None;
    }
    rf_win::cliphist::make_no_activate(hwnd);
    Some((handle, hwnd))
}

/// Puts the panel away and gives the keys back. Safe at any time.
pub fn close(cx: &mut App) {
    crate::shell::keylayer::set_clip_open(cx, false);
    let Some(w) = cx.try_global::<ClipWin>() else { return };
    if w.mode == Mode::Closed {
        return;
    }
    let (handle, hwnd) = (w.handle, w.hwnd);
    cx.update_global::<ClipWin, _>(|w, _| {
        w.mode = Mode::Closed;
        w.note = None;
    });
    rf_win::dock::panel::hide(hwnd);
    let _ = handle.update(cx, |v, _, cx| v.on_hidden(cx));
}

/// A key of the list, from the keyboard layer.
pub fn key(k: ClipKey, cx: &mut App) {
    if !is_list_open(cx) {
        return;
    }
    let len = history().lock().len();
    match k {
        ClipKey::Esc => close(cx),
        ClipKey::Enter => {
            let at = cx.global::<ClipWin>().selected;
            choose(at, cx);
        }
        ClipKey::Delete => {
            let at = cx.global::<ClipWin>().selected;
            delete_at(at, cx);
        }
        _ => {
            if len == 0 {
                return;
            }
            let to = move_selection(cx.global::<ClipWin>().selected, len, k);
            cx.update_global::<ClipWin, _>(|w, _| w.selected = to);
            redraw(cx);
        }
    }
}

fn redraw(cx: &mut App) {
    if let Some(handle) = cx.try_global::<ClipWin>().map(|w| w.handle) {
        let _ = handle.update(cx, |_, window, _| window.refresh());
    }
}

/// The entry at this place of the list (pinned first, then newest first).
fn entry_at(at: usize) -> Option<Entry> {
    history().lock().entries().nth(at).cloned()
}

fn delete_at(at: usize, cx: &mut App) {
    if let Some(e) = entry_at(at) {
        history().lock().remove(e.id);
    }
    let len = history().lock().len();
    cx.update_global::<ClipWin, _>(|w, _| w.selected = w.selected.min(len.saturating_sub(1)));
    resize(cx);
}

fn toggle_pin(at: usize, cx: &mut App) {
    if let Some(e) = entry_at(at) {
        history().lock().toggle_pin(e.id);
    }
    redraw(cx);
}

fn clear_all(cx: &mut App) {
    // (pinned entries stay: that is what a pin is for)
    history().lock().clear(true);
    cx.update_global::<ClipWin, _>(|w, _| w.selected = 0);
    resize(cx);
}

/// The list changed length: the panel is as high as its rows.
fn resize(cx: &mut App) {
    let Some(w) = cx.try_global::<ClipWin>() else { return };
    if w.mode != Mode::List {
        return;
    }
    let (hwnd, old) = (w.hwnd, w.rect);
    let scale = (old.width() as f32 / WIDTH).max(0.5);
    let h = (height_for(history().lock().len()) * scale).round() as i32;
    // (the top-left stays: a panel that stood above the cursor is a little off after a delete, which a look will tell)
    let rect = Rect::from_xywh(old.left, old.top, old.width(), h);
    rf_win::dock::panel::show_at(hwnd, rect);
    cx.update_global::<ClipWin, _>(|w, _| w.rect = rect);
    redraw(cx);
}

/// Pastes the entry at this place: the panel goes away, then the entry is written and Ctrl+V sent on a background thread.
fn choose(at: usize, cx: &mut App) {
    let Some(entry) = entry_at(at) else { return };
    let target = cx.global::<ClipWin>().target;
    close(cx);
    let Some(listener) = LISTENER.lock().clone() else { return };
    let kept = entry.kept;
    cx.spawn(async move |cx| {
        let result = cx.background_executor().spawn(async move { paste::paste(&kept, target, &listener) }).await;
        cx.update(|cx| {
            if result != PasteResult::Sent {
                log::info!("clipboard history: the paste was not sent ({result:?})");
            }
            if let Some(note) = note_for(result) {
                show_note(note, cx);
            }
        });
    })
    .detach();
}

/// The one line that says the entry is on the clipboard and has to be pasted by hand. It stands where the list stood.
fn show_note(note: &'static str, cx: &mut App) {
    let Some(w) = cx.try_global::<ClipWin>() else { return };
    let (handle, hwnd, old) = (w.handle, w.hwnd, w.rect);
    let scale = (old.width() as f32 / WIDTH).max(0.5);
    let rect = Rect::from_xywh(old.left, old.top, old.width(), ((NOTE_H + 2.0 * PAD) * scale).round() as i32);
    if !rf_win::dock::panel::show_at(hwnd, rect) {
        return;
    }
    let at = Instant::now();
    cx.update_global::<ClipWin, _>(|w, _| {
        w.mode = Mode::Note;
        w.rect = rect;
        w.note = Some((note, at));
    });
    let _ = handle.update(cx, |v, window, cx| v.on_shown(window, cx));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(NOTE_FOR).await;
        cx.update(|cx| {
            // (a newer note, or an opened list, is not ours to close)
            if cx.try_global::<ClipWin>().is_some_and(|w| w.mode == Mode::Note && w.note.is_some_and(|(_, t)| t == at)) {
                close(cx);
            }
        });
    })
    .detach();
}

// ---------------------------------------------------------------- the view

pub struct ClipPanel {
    hwnd: isize,
    popup: Option<PopupGlass>,
    _glass: Option<Task<()>>,
    _guard: Option<Task<()>>,
}

impl ClipPanel {
    fn new(window: &mut Window, _cx: &mut Context<Self>) -> Self {
        ClipPanel { hwnd: crate::look::window::hwnd_of(window), popup: None, _glass: None, _guard: None }
    }

    fn on_shown(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_none() {
            self.popup = Some(PopupGlass::start_dock_panel(self.hwnd, crate::settings::effective_dark()));
            self._glass = Some(glass_watch::watch(cx, |this: &mut Self| this.popup.as_mut()));
        }
        // The panel goes away when another window takes the foreground, or a click lands outside it: the program in front keeps the
        // keyboard all along, so these are the only two things that tell us the user has moved on.
        self._guard = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                if this.update(cx, |_, cx| guard_tick(cx)).is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn on_hidden(&mut self, cx: &mut Context<Self>) {
        self.popup = None;
        self._glass = None;
        self._guard = None;
        cx.notify();
    }
}

fn guard_tick(cx: &mut Context<ClipPanel>) {
    let Some(w) = cx.try_global::<ClipWin>() else { return };
    if w.mode != Mode::List {
        return;
    }
    let (hwnd, target, rect) = (w.hwnd, w.target, w.rect);
    let front = rf_win::window::foreground();
    let outside = rf_win::dock::panel::any_button_down()
        && rf_win::dock::panel::cursor().is_some_and(|(x, y)| x < rect.left || x >= rect.right || y < rect.top || y >= rect.bottom);
    if (front != target && front != hwnd) || outside {
        cx.defer(close);
    }
}

impl Render for ClipPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(win) = cx.try_global::<ClipWin>() else { return div().size_full().into_any_element() };
        if win.mode == Mode::Closed {
            return div().size_full().into_any_element();
        }
        let dark = crate::settings::effective_dark();
        let pal = Palette { mix: if dark { 0.0 } else { 1.0 } };
        let fill = glass_watch::dock_panel_fill(dark, self.popup.as_ref().is_none_or(|g| g.fallback()));
        let (text, secondary) = (pal.text().hsla(), pal.text_secondary().hsla());
        let (hover, pressed, field) = (pal.hover_fill().hsla(), pal.press_plate().hsla(), pal.field_fill().hsla());
        let mut body = v_flex().size_full().p(px(PAD));

        if let Some((note, _)) = win.note.filter(|_| win.mode == Mode::Note) {
            let line = if note == "elevated" { t!("Kopyalandı. Bu pencere yönetici olarak çalışıyor, Ctrl+V'ye kendiniz basın.") } else { t!("Kopyalandı. Yapıştırmak için Ctrl+V'ye basın.") };
            body = body.child(div().h(px(NOTE_H)).px(px(8.)).flex().items_center().text_color(text).child(line));
        } else {
            let selected = win.selected;
            let rows: Vec<Entry> = history().lock().entries().cloned().collect();
            let clear = div()
                .id("clip-clear")
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .bg(field)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .child(t!("Tümünü temizle"))
                .on_click(cx.listener(|_, _, _, cx| cx.defer(clear_all)));
            body = body.child(
                h_flex()
                    .h(px(HEAD_H))
                    .px(px(8.))
                    .items_center()
                    .justify_between()
                    .child(div().text_color(secondary).child(t!("Pano geçmişi")))
                    .when(!rows.is_empty(), |d| d.child(clear)),
            );
            if rows.is_empty() {
                body = body.child(div().h(px(EMPTY_H)).flex().items_center().justify_center().text_color(secondary).child(t!("Henüz kopyalanan bir şey yok")));
            }
            let (start, end) = visible_rows(selected, rows.len());
            for (i, e) in rows.iter().enumerate().take(end).skip(start) {
                let (icon, label) = match preview(&e.kept) {
                    Preview::Text(s) => (L::FileText, s),
                    Preview::File(n) => (L::File, n),
                    Preview::Files(n) => (L::Files, t!("{n} dosya").replace("{n}", &n.to_string())),
                    Preview::Image(Some((w, h))) => (L::Image, t!("Resim {w} x {h}").replace("{w}", &w.to_string()).replace("{h}", &h.to_string())),
                    Preview::Image(None) => (L::Image, t!("Resim {w} x {h}").replace("{w}", "?").replace("{h}", "?")),
                };
                let pinned = e.pinned;
                let small = |id: &'static str, icon: L| {
                    div().id((id, i)).size(px(26.)).flex().items_center().justify_center().rounded(px(6.)).cursor_pointer().hover(move |s| s.bg(pressed)).child(Icon::new(icon).size(px(14.)).text_color(secondary))
                };
                body = body.child(
                    h_flex()
                        .id(("clip-row", i))
                        .h(px(ROW_H))
                        .px(px(8.))
                        .gap(px(8.))
                        .items_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .when(i == selected, |d| d.bg(hover))
                        .hover(move |s| s.bg(hover))
                        .child(Icon::new(icon).size(px(16.)).flex_shrink_0().text_color(text))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .child(small("clip-pin", if pinned { L::PinOff } else { L::Pin }).on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.defer(move |cx| toggle_pin(i, cx));
                        })))
                        .child(small("clip-del", L::X).on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.defer(move |cx| delete_at(i, cx));
                        })))
                        .on_click(cx.listener(move |_, _, _, cx| cx.defer(move |cx| choose(i, cx)))),
                );
            }
        }
        div().id("clip-panel").size_full().bg(fill).text_color(text).text_size(px(13.)).child(body).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // (explicit names: `super::*` would bring the toolkit's own `test` attribute along and shadow the standard one)
    use super::{ClipKey, Kept, MAX_ROWS, Preview, height_for, image_size, move_selection, note_for, preview, visible_rows};
    use rf_win::cliphist::paste::PasteResult;
    use std::path::PathBuf;

    #[test]
    fn the_panel_is_as_high_as_its_rows_up_to_a_page() {
        assert!(height_for(0) >= height_for(1), "the empty line is at least a row high");
        assert!(height_for(1) < height_for(MAX_ROWS));
        assert_eq!(height_for(MAX_ROWS), height_for(50), "more rows scroll instead of growing");
    }

    #[test]
    fn up_and_down_stop_at_the_ends_and_home_end_and_pages_jump() {
        assert_eq!(move_selection(0, 5, ClipKey::Up), 0);
        assert_eq!(move_selection(4, 5, ClipKey::Down), 4);
        assert_eq!(move_selection(2, 5, ClipKey::Down), 3);
        assert_eq!(move_selection(2, 5, ClipKey::Home), 0);
        assert_eq!(move_selection(2, 5, ClipKey::End), 4);
        assert_eq!(move_selection(3, 30, ClipKey::PageDown), 3 + MAX_ROWS);
        assert_eq!(move_selection(28, 30, ClipKey::PageDown), 29);
        assert_eq!(move_selection(3, 30, ClipKey::PageUp), 0);
        assert_eq!(move_selection(0, 0, ClipKey::Down), 0, "an empty list has nothing to select");
    }

    #[test]
    fn the_visible_rows_always_hold_the_selection() {
        assert_eq!(visible_rows(2, 5), (0, 5));
        for len in [9usize, 20, 50] {
            for sel in 0..len {
                let (s, e) = visible_rows(sel, len);
                assert_eq!(e - s, MAX_ROWS);
                assert!((s..e).contains(&sel), "len {len}, selected {sel}: {s}..{e}");
                assert!(e <= len);
            }
        }
    }

    #[test]
    fn a_text_row_is_its_first_line_folded_and_cut() {
        assert_eq!(preview(&Kept::Text("\n  hello   big\tworld \nsecond".into())), Preview::Text("hello big world".into()));
        let long = "x".repeat(500);
        assert_eq!(preview(&Kept::Text(long)), Preview::Text("x".repeat(120)));
    }

    #[test]
    fn a_file_row_is_the_name_or_the_count() {
        let one = Kept::Files { paths: vec![PathBuf::from(r"C:\a\report.pdf")], move_: false };
        assert_eq!(preview(&one), Preview::File("report.pdf".into()));
        let many = Kept::Files { paths: vec![PathBuf::from("a"), PathBuf::from("b"), PathBuf::from("c")], move_: true };
        assert_eq!(preview(&many), Preview::Files(3));
    }

    #[test]
    fn a_picture_row_reads_its_size_from_the_head_of_the_bytes() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(image_size(&png, true), Some((640, 480)));
        assert_eq!(image_size(&png[..10], true), None);
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4..8].copy_from_slice(&320i32.to_le_bytes());
        dib[8..12].copy_from_slice(&(-200i32).to_le_bytes());
        assert_eq!(image_size(&dib, false), Some((320, 200)), "a top-down bitmap has a negative height");
        assert_eq!(preview(&Kept::Image { png_or_dib: png, is_png: true }), Preview::Image(Some((640, 480))));
    }

    #[test]
    fn only_a_refused_paste_says_something() {
        assert_eq!(note_for(PasteResult::Sent), None);
        assert_eq!(note_for(PasteResult::Failed), None);
        assert_eq!(note_for(PasteResult::TargetElevated), Some("elevated"));
        assert_eq!(note_for(PasteResult::KeysHeld), Some("copied"));
        assert_eq!(note_for(PasteResult::NotForeground), Some("copied"));
    }
}
