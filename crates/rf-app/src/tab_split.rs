//! A tab dragged onto the edge of the folder splits the view (discussion 3230): the tab's folder and the one of the tab used before it
//! stand side by side in one tab. Let go of in the middle, the tab goes into a window of its own, as before.
//! Over another window's edge it splits that window's view, and in the middle it becomes one of its tabs, as before.
//! Where the view is split already, it takes the place of the pane at that edge, and that pane becomes a tab of its own.

use gpui::*;
use rf_ui::FluentBuilder as _;

use super::{FolderView, Location, Tab, TabDrag, TabDragPopupHost, Workspace, beside_slot, dual_pane_allowed, recent_order};
use crate::theme::Palette;

/// The share of the folder's width (or height, with the panes one above the other) that each edge takes. WHY not half: the middle
/// has to stay wide enough to hit for the drop that was there before, the new window.
const EDGE: f32 = 0.3;

/// Where a dragged tab would go in the split.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct TabSplit {
    /// The tab it joins (an index into the window's tabs).
    partner: usize,
    /// It becomes the first pane (the left or the upper one), not the second.
    first: bool,
}

/// The edge `at` is over, in a folder that begins at `start` and is `size` long: the first pane's (`Some(true)`), the second one's
/// (`Some(false)`) or none. `reversed`: the first pane stands at the far end (right to left).
fn edge_at(at: f32, start: f32, size: f32, reversed: bool) -> Option<bool> {
    let share = (at - start) / size;
    if !(0. ..=1.).contains(&share) {
        return None;
    }
    let near = share < EDGE;
    (near || share > 1. - EDGE).then_some(near != reversed)
}

/// [`edge_at`] for the pointer in the folder's area `b`: its sides, or with the panes one above the other its top and bottom.
fn edge_over(at: Point<Pixels>, b: Bounds<Pixels>, cx: &App) -> Option<bool> {
    if cx.global::<crate::settings::Settings>().dual_pane_vertical {
        edge_at(f32::from(at.x), f32::from(b.left()), f32::from(b.size.width), gpui::layout_rtl())
    } else {
        edge_at(f32::from(at.y), f32::from(b.top()), f32::from(b.size.height), false)
    }
}

/// The tab that dragged tab `ix` joins: of the others, the one used last. WHY not the tab in front: the press that starts a drag
/// brings the dragged tab itself to the front. `order` is [`recent_order`]'s.
fn partner_of(ix: usize, order: &[usize]) -> Option<usize> {
    order.iter().copied().find(|i| *i != ix)
}

/// The split shown in the other window a dragged tab is over, if it is over an edge there.
pub(super) fn split_in_other_window(cx: &App) -> Option<(WeakEntity<Workspace>, TabSplit)> {
    let over = cx.try_global::<TabDragPopupHost>()?.hovered_target.clone()?;
    let to = over.upgrade()?.read(cx).tab_split?;
    Some((over, to))
}

/// Whether the dragged tab is over another window, or shown in its tab bar.
fn over_other_window(cx: &App) -> bool {
    cx.try_global::<TabDragPopupHost>().is_some_and(|h| h.hovered_target.is_some() || h.snapped.is_some())
}

impl Workspace {
    /// A tab dragged over the folder: finds the edge it is over, so that the half it would take is shown.
    pub(super) fn tab_split_over(&mut self, ev: &DragMoveEvent<TabDrag>, cx: &mut Context<Self>) {
        let ix = ev.drag(cx).ix;
        let (at, b) = (ev.event.position, ev.bounds);
        // (the window the drag began in hears every move, also over another window that lies on top of it)
        let here = b.contains(&at) && !over_other_window(cx);
        let to = here.then(|| self.tab_split_at(ix, at, b, cx)).flatten();
        self.show_tab_split(to, cx);
    }

    /// A tab of another window is over this one, at `at`. On an edge of the folder it would join the tab in front.
    pub(super) fn tab_split_over_from_outside(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let area = self.list_area.get();
        let can_split = cx.try_global::<TabDragPopupHost>().is_some_and(|h| h.can_split);
        let to = (can_split && area.contains(&at) && self.can_split(self.active, cx))
            .then(|| edge_over(at, area, cx))
            .flatten()
            .map(|first| TabSplit { partner: self.active, first });
        self.show_tab_split(to, cx);
    }

    fn show_tab_split(&mut self, to: Option<TabSplit>, cx: &mut Context<Self>) {
        if self.tab_split != to {
            self.tab_split = to;
            cx.notify();
        }
    }

    /// Whether tab `i` can have two panes: Settings and the Open / Save window stay single, as in `toggle_dual_pane`.
    fn can_split(&self, i: usize, cx: &App) -> bool {
        self.tabs.get(i).is_some_and(|t| dual_pane_allowed(self.picker.is_some(), matches!(t.left.read(cx).location(), Location::Settings)))
    }

    /// Whether tab `i` can become a pane of another tab: one that has two panes itself cannot.
    fn can_be_pane(&self, i: usize, cx: &App) -> bool {
        self.can_split(i, cx) && self.tabs[i].right.is_none()
    }

    fn tab_split_at(&mut self, ix: usize, at: Point<Pixels>, b: Bounds<Pixels>, cx: &App) -> Option<TabSplit> {
        let first = edge_over(at, b, cx)?;
        let partner = partner_of(ix, &recent_order(&self.tab_uses()))?;
        (self.can_be_pane(ix, cx) && self.can_split(partner, cx)).then_some(TabSplit { partner, first })
    }

    /// Tab `ix` was let go of over an edge: it becomes a pane of the tab it joins, with its history and selection, and has the focus.
    pub(super) fn split_with_tab(&mut self, ix: usize, to: TabSplit, window: &mut Window, cx: &mut Context<Self>) {
        let TabSplit { partner, first } = to;
        // (the indexes are from the last move of the pointer: a tab may have closed since, its drive pulled out)
        if ix == partner || ix >= self.tabs.len() || partner >= self.tabs.len() || self.tabs[ix].right.is_some() {
            return;
        }
        let dragged = self.tabs.remove(ix).left;
        let partner = if ix < partner { partner - 1 } else { partner };
        self.add_pane(dragged, TabSplit { partner, first }, window, cx);
    }

    /// A tab of another window, showing `loc`, was let go of over an edge of this one: it becomes a pane here. As a tab does that goes to
    /// another window, it opens its folder anew. Where it cannot be a pane any more, it becomes a tab, so it is never lost.
    pub(super) fn split_with_place(&mut self, loc: Location, to: TabSplit, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_split(to.partner, cx) {
            return self.open_tab(loc, window, cx);
        }
        let view = self.new_view(loc, window, cx);
        self.add_pane(view, to, window, cx);
    }

    /// `view` becomes a pane of the tab `to` names, and has the focus. With two panes there already it takes the place of the one on its
    /// side, which goes on as a tab of its own right after this one, with its history and selection: nothing that was open is closed.
    fn add_pane(&mut self, view: Entity<FolderView>, to: TabSplit, window: &mut Window, cx: &mut Context<Self>) {
        let TabSplit { partner, first } = to;
        let tab = &mut self.tabs[partner];
        let second = tab.right.take();
        let (stays, leaves) = match second {
            Some(second) if first => (second, Some(tab.left.clone())),
            second => (tab.left.clone(), second),
        };
        (tab.left, tab.right) = if first { (view, Some(stays)) } else { (stays, Some(view)) };
        tab.right_active = !first;
        // (a comparison of the two panes ends with the pair)
        for v in [Some(&tab.left), tab.right.as_ref()].into_iter().flatten() {
            v.update(cx, |v, _| {
                v.leave_split();
                v.dual = true;
            });
        }
        if let Some(leaves) = leaves {
            leaves.update(cx, |v, _| v.leave_split());
            let at = beside_slot::<()>(&self.pinned_flags(), &[], partner, &());
            self.tabs.insert(at, Tab::new(leaves));
        }
        self.tab_scrolled_to = None;
        self.activate(partner, window, cx);
        cx.notify();
    }

    /// The two halves shown over the folder while a tab is held over an edge: the one it would take in the accent colour, and the
    /// other with the name of the folder that will stand there (what is behind it is the dragged tab's own folder).
    pub(super) fn render_tab_split(&self, p: &Palette, cx: &App) -> Option<AnyElement> {
        // (a drag that ended elsewhere, or with Escape, sends no last move)
        let TabSplit { partner, first } = self.tab_split.filter(|_| cx.has_active_drag())?;
        let side_by_side = cx.global::<crate::settings::Settings>().dual_pane_vertical;
        let name = |i: usize| self.tabs.get(i).map(|t| t.name.clone().unwrap_or_else(|| t.left.read(cx).title(cx)));
        // (a tab of this window is in front while it is dragged; another window's brings its name along)
        let dragged = if self.ext_tab_drag_over { cx.try_global::<TabDragPopupHost>()?.title.to_string() } else { name(self.active)? };
        // (with two panes there, the one that stays: the other gives its place to the dragged tab)
        let partner = match self.tabs.get(partner).and_then(|t| t.right.as_ref().map(|right| if first { right } else { &t.left })) {
            Some(stays) => stays.read(cx).title(cx),
            None => name(partner)?,
        };
        let half = |text: String, lit: bool| {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                // (opaque: the palette's own lets the window's material through, and here the list behind it)
                .bg(Hsla { a: 1., ..p.content_bg })
                .text_color(if lit { p.text } else { p.text_secondary })
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(text))
                .when(lit, |d| d.relative().child(div().absolute().inset_0().bg(p.accent.opacity(0.18)).border_2().border_color(p.accent)))
        };
        let (a, b) = if first { (half(dragged, true), half(partner, false)) } else { (half(partner, false), half(dragged, true)) };
        Some(div().absolute().inset_0().flex().when(!side_by_side, |d| d.flex_col()).child(a).child(b).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{edge_at, partner_of};

    #[test]
    fn the_edges_split_and_the_middle_does_not() {
        // a folder from 300 to 1300
        assert_eq!(edge_at(310., 300., 1000., false), Some(true));
        assert_eq!(edge_at(590., 300., 1000., false), Some(true));
        assert_eq!(edge_at(800., 300., 1000., false), None);
        assert_eq!(edge_at(1010., 300., 1000., false), Some(false));
        assert_eq!(edge_at(1300., 300., 1000., false), Some(false));
        // outside it, and before it has been laid out
        assert_eq!(edge_at(299., 300., 1000., false), None);
        assert_eq!(edge_at(1301., 300., 1000., false), None);
        assert_eq!(edge_at(0., 0., 0., false), None);
    }

    #[test]
    fn right_to_left_the_first_pane_is_at_the_right() {
        assert_eq!(edge_at(10., 0., 1000., true), Some(false));
        assert_eq!(edge_at(990., 0., 1000., true), Some(true));
        assert_eq!(edge_at(500., 0., 1000., true), None);
    }

    #[test]
    fn a_dragged_tab_joins_the_tab_used_before_it() {
        // tab 2 was pressed, so it is the one used last; tab 0 was in front until then
        assert_eq!(partner_of(2, &[2, 0, 1]), Some(0));
        assert_eq!(partner_of(0, &[2, 0, 1]), Some(2));
        assert_eq!(partner_of(0, &[0]), None);
    }
}
