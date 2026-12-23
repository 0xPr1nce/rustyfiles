//! A press starts a generation before either worker starts. A second press, Win+V or a
//! change of shell invalidates both workers and any pending Windows fallback.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::*;
use rf_win::inputlang::search as keyboard;
use rf_win::cliphist::{caret, paste};
use rf_win::dock::panel;
use rf_win::shellhost::input_panel::{self, View};
use rf_win::winkey::{EmojiKey, Shared};

use super::data;
use super::grid::{Grid, Layout};
use super::history::worker::History;
use super::view::Panel;
use crate::settings::Settings;
use crate::shell::keylayer;

static GENERATION: AtomicU64 = AtomicU64::new(0);

struct Session {
    generation: u64,
    target: isize,
    shared: Arc<Shared>,
    shown: Option<Layout>,
    input: mpsc::Sender<EmojiKey>,
    pending_edits: usize,
    language: &'static str,
}

impl Global for Session {}

struct Popup {
    handle: WindowHandle<Panel>,
    hwnd: isize,
    background: WindowBackgroundAppearance,
    glass: bool,
}

impl Global for Popup {}

fn token(generation: u64) -> u16 {
    (generation % u64::from(u16::MAX)) as u16 + 1
}

/// Only an actual failure belongs to Windows. A cancelled opening must leave both panels shut.
fn request_windows(generation: u64, latest: u64, target: isize, front: isize) -> bool {
    generation == latest && (target == 0 || target == front)
}

fn current(generation: u64, cx: &App) -> bool {
    cx.try_global::<Session>().is_some_and(|s| s.generation == generation)
}

fn valid(s: &Session, cx: &App) -> bool {
    s.language == rf_i18n::active().code() && keylayer::emoji_enabled(cx) && s.shared.emoji_on() && !s.shared.standing_down()
        && rf_win::window::foreground() == s.target
        && (s.shown.is_none() || s.shared.emoji_session() == token(s.generation))
}

pub(crate) fn toggle(shared: Arc<Shared>, cx: &mut App) {
    if let Some(s) = cx.try_global::<Session>() {
        if s.shown.is_some() {
            dismiss(s.generation, cx);
        } else {
            cancel(cx);
        }
        return;
    }
    // Finish any closing frame before invalidating its hide timer.
    hide(cx);
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    let target = rf_win::window::foreground();
    let (input, mut keys) = mpsc::channel(rf_win::winkey::queue::CAPACITY);
    cx.set_global(Session { generation, target, shared, shown: None, input, pending_edits: 0, language: rf_i18n::active().code() });
    if target == 0 {
        fallback(generation, target, cx);
        return;
    }
    let names = data::load(cx);
    let history = History::start(cx);
    let placement = cx.background_executor().spawn(async move {
        Layout::monitor(caret::find_anchor(target))
    });
    cx.spawn(async move |cx| {
        let layout = placement.await;
        let index = names.await;
        let executor = cx.background_executor().clone();
        let ready = cx.background_executor().spawn(async move {
            let index = index?;
            // A slow portable drive must not hold up the panel.
            let read = history.open(index.entries());
            let timeout = executor.timer(Duration::from_millis(150));
            futures::pin_mut!(read, timeout);
            let prefs = match futures::future::select(read, timeout).await {
                futures::future::Either::Left((prefs, _)) => prefs,
                futures::future::Either::Right(_) => Default::default(),
            };
            let grid = Grid::new(layout?, prefs.recent, index.entries().iter().enumerate()
                .filter(|(id, e)| *id == e.family).map(|(id, e)| (id, usize::from(e.group))))?;
            Some((index, grid, prefs.tone, keyboard::layout(target)?))
        }).await;
        cx.update(|cx| {
            if !current(generation, cx) {
                return;
            }
            if target != rf_win::window::foreground() || !keylayer::emoji_enabled(cx) {
                cancel(cx);
                return;
            }
            if let Some((index, grid, tone, keyboard)) = ready && index.code == rf_i18n::active().code()
                && show(index, grid, tone, keyboard, generation, cx) {
                // One ordered stream per opening. Navigation waits for the preceding translation,
                // while the dispatcher and all other windows keep running.
                cx.spawn(async move |cx| {
                    while let Some(key) = keys.next().await {
                        if GENERATION.load(Ordering::Acquire) != generation {
                            break;
                        }
                        let stroke = cx.background_executor().spawn(async move { keyboard::translate(target, key) }).await;
                        if !cx.update(|cx| {
                            if !current(generation, cx) {
                                return false;
                            }
                            if let Some((layout, stroke)) = stroke && valid(cx.global::<Session>(), cx) {
                                if edits(key) {
                                    cx.global_mut::<Session>().pending_edits -= 1;
                                }
                                let handle = cx.global::<Popup>().handle;
                                if handle.update(cx, |v, _, cx| v.input(layout, stroke, cx)).is_ok() {
                                    return true;
                                }
                            }
                            cancel(cx);
                            false
                        }) {
                            break;
                        }
                    }
                }).detach();
                return;
            }
            fallback(generation, target, cx);
        });
    }).detach();
}

fn fallback(generation: u64, target: isize, cx: &mut App) {
    if !current(generation, cx) {
        return;
    }
    cx.remove_global::<Session>();
    cx.background_executor().spawn(async move {
        let current_target = || request_windows(generation, GENERATION.load(Ordering::Acquire), target, rf_win::window::foreground());
        if current_target() && let Err(e) = input_panel::show_if(View::Emoji, current_target) {
            log::warn!("Win+.: Windows could not open its emoji panel: {e}");
        }
    }).detach();
}

fn window_for(layout: Layout, cx: &mut App) -> Option<(WindowHandle<Panel>, isize, bool)> {
    let s = cx.global::<Settings>();
    let available = crate::settings::glass_available();
    let auto = available && s.backdrop_in_use() == crate::settings::BackdropPref::Glass;
    let (glass, background, opaque) = s.menu_material.for_panel(auto, false, crate::settings::materials_available(), available)
        .unwrap_or_else(|| (auto, crate::theme::popup_material(auto), false));
    if let Some(w) = cx.try_global::<Popup>() {
        if w.background == background && w.glass == glass && panel::exists(w.hwnd) {
            return Some((w.handle, w.hwnd, glass));
        }
        let old = cx.remove_global::<Popup>();
        let _ = old.handle.update(cx, |_, window, _| window.remove_window());
    }

    let r = layout.rect;
    let origin = point(px(r.left as f32 / layout.scale), px(r.top as f32 / layout.scale));
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(px(layout.width), px(layout.height))))),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        inactive_frame_interval: None,
        window_background: background,
        ..Default::default()
    };
    let handle = cx.open_window_sync(opts, move |window, cx| {
        window.on_window_should_close(cx, |_, cx| {
            cx.defer(cancel);
            false
        });
        cx.new(|_| Panel::new(opaque))
    }).ok()?;
    let hwnd = handle.update(cx, |_, window, cx| {
        crate::theme::style_popup(window, cx, crate::theme::Palette::for_window(window).dark, false)
    }).ok()?;
    if hwnd == 0 || !rf_win::cliphist::make_no_activate(hwnd) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        return None;
    }
    cx.set_global(Popup { handle, hwnd, background, glass });
    Some((handle, hwnd, glass))
}

fn show(index: Arc<data::Index>, grid: Grid, tone: u8, keyboard: keyboard::Layout, generation: u64, cx: &mut App) -> bool {
    let layout = grid.layout;
    let Some((handle, hwnd, glass)) = window_for(layout, cx) else { return false };
    if !valid(cx.global::<Session>(), cx) || !panel::show_at(hwnd, layout.rect) {
        return false;
    }
    if !rf_win::cliphist::panel_visible(hwnd) || rf_win::window::foreground() != cx.global::<Session>().target {
        panel::hide(hwnd);
        return false;
    }
    if handle.update(cx, |v, window, cx| v.show(index, grid, tone, keyboard, generation, hwnd, glass, window, cx)).is_err() {
        panel::hide(hwnd);
        return false;
    }
    let s = cx.global_mut::<Session>();
    s.shown = Some(layout);
    s.shared.set_emoji_session(token(generation));
    cx.spawn(async move |cx| {
        let mut layout = layout;
        let mut ticks = 0;
        loop {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            ticks += 1;
            let next = if ticks == 10 {
                ticks = 0;
                cx.background_executor().spawn(async move { Layout::monitor(layout.anchor) }).await
            } else {
                Some(layout)
            };
            if !cx.update(|cx| {
                if !current(generation, cx) {
                    return false;
                }
                let s = cx.global::<Session>();
                let outside = panel::any_button_down() && panel::cursor().is_some_and(|(x, y)| !layout.rect.contains(x, y));
                if outside || !valid(s, cx) || !rf_win::cliphist::panel_visible(hwnd) {
                    cancel(cx);
                    return false;
                }
                let Some(next) = next else {
                    cancel(cx);
                    return false;
                };
                if !s.shared.renew_emoji(token(generation)) {
                    cancel(cx);
                    return false;
                }
                if next != layout {
                    if !panel::reposition(hwnd, next.rect) || handle.update(cx, |v, _, cx| v.resize(next, cx)).is_err() {
                        cancel(cx);
                        return false;
                    }
                    layout = next;
                    cx.global_mut::<Session>().shown = Some(next);
                }
                true
            }) {
                break;
            }
        }
    }).detach();
    true
}

pub(crate) fn cancel(cx: &mut App) {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    if cx.has_global::<Session>() {
        let s = cx.remove_global::<Session>();
        if s.shown.is_some() {
            s.shared.set_emoji_session(0);
        }
    }
    hide(cx);
}

fn hide(cx: &mut App) {
    let Some(w) = cx.try_global::<Popup>() else { return };
    let (hwnd, handle) = (w.hwnd, w.handle);
    if rf_win::cliphist::panel_visible(hwnd) {
        panel::hide(hwnd);
    }
    let _ = handle.update(cx, |v, _, cx| v.hide(cx));
}

pub(super) fn dismiss(generation: u64, cx: &mut App) {
    if !current(generation, cx) {
        return;
    }
    let s = cx.remove_global::<Session>();
    s.shared.set_emoji_session(0);
    if !crate::settings::animations() {
        hide(cx);
        return;
    }
    let handle = cx.global::<Popup>().handle;
    let _ = handle.update(cx, |v, _, cx| v.closing(cx));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(u64::from(panel::ANIM_MS))).await;
        cx.update(|cx| {
            if GENERATION.load(Ordering::Acquire) == generation {
                hide(cx);
            }
        });
    }).detach();
}

fn edits(key: EmojiKey) -> bool {
    matches!(key, EmojiKey::Text { .. } | EmojiKey::Backspace)
}

pub(crate) fn key(key: EmojiKey, session: u16, cx: &mut App) {
    let Some(s) = cx.try_global::<Session>() else { return };
    if s.shown.is_none() || token(s.generation) != session {
        return;
    }
    if !valid(s, cx) {
        cancel(cx);
        return;
    }
    let s = cx.global_mut::<Session>();
    if s.input.try_send(key).is_err() {
        cancel(cx);
    } else if edits(key) {
        s.pending_edits += 1;
    }
}

pub(super) fn choose(generation: u64, id: usize, text: String, cx: &mut App) {
    if !current(generation, cx) {
        return;
    }
    let s = cx.global::<Session>();
    let Some(layout) = s.shown else { return };
    // A mouse click or a delayed Enter can race the worker translating a new letter.
    if s.pending_edits != 0 {
        return;
    }
    if !valid(s, cx) {
        cancel(cx);
        return;
    }
    let (target, owner) = (s.target, cx.global::<Popup>().hwnd);
    let history = cx.global::<History>().clone();
    dismiss(generation, cx);
    cx.spawn(async move |cx| {
        let result = cx.background_executor().spawn(async move {
            let listener = crate::clip_panel::listener();
            paste::paste_text_with(text, target, owner, listener.as_deref(), || history.pick(id))
        }).await;
        cx.update(|cx| {
            if GENERATION.load(Ordering::Acquire) == generation {
                crate::clip_panel::paste_note(result, layout.rect, layout.scale, cx);
            }
        });
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::{request_windows, token};

    #[test]
    fn a_failed_open_falls_back_only_for_the_same_request_and_target() {
        assert!(request_windows(7, 7, 10, 10));
        assert!(request_windows(7, 7, 0, 0));
        assert!(!request_windows(7, 8, 10, 10));
        assert!(!request_windows(7, 7, 10, 11));
        assert!(!request_windows(7, 8, 0, 0));
        assert_ne!(token(65535), 0);
        assert_ne!(token(65535), token(65536));
    }
}
