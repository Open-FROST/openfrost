//! This module manages focus-into-view scrolling and scrollbar painting for
//! [`super::sheet::DialogSheet`].

use std::any::Any;

use super::Dialog;
use crate::access::{A11ySnapshot, NodeId, NodeIdMap};
use crate::geometry::Rect;
use crate::render::PaintCx;
use crate::theme::CORNER_RADIUS;
use crate::widget::Widget;

pub(super) const EDGE_SLACK: f32 = 0.5;

// The viewport translation and its inverse can round in different directions.
pub(super) fn reflowed(a: Rect, b: Rect) -> bool {
    (a.y - b.y).abs() > EDGE_SLACK || (a.h - b.h).abs() > EDGE_SLACK
}

const FOCUS_SCROLL_MARGIN: f32 = 6.0;
const SCROLLBAR_W: f32 = 4.0;
const SCROLLBAR_MIN_H: f32 = 20.0;

/// `Reveal` says when a publish scrolls a dialog to its focus target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Reveal {
    /// The focus moved, so the target scrolls into view.
    Force,
    /// The target scrolls into view when it is new, or when a reflow moved it while it showed.
    Track,
    /// A wheel scroll caused the publish, the dialog's own or a child's. The dialog notes where
    /// the target is and keeps its offset.
    Hold,
}

impl Reveal {
    /// `for_publish` picks the mode of a publish. A focus move wins over a wheel scroll.
    pub(crate) fn for_publish(focus_moved: bool, wheel: bool) -> Reveal {
        match (focus_moved, wheel) {
            (true, _) => Reveal::Force,
            (false, true) => Reveal::Hold,
            (false, false) => Reveal::Track,
        }
    }

    /// `scrolls` reports whether the dialog scrolls to a target that is `fresh` or `reflowed`.
    pub(super) fn scrolls(self, fresh: bool, reflowed: bool) -> bool {
        match self {
            Reveal::Force => true,
            Reveal::Track => fresh || reflowed,
            Reveal::Hold => false,
        }
    }
}

pub(super) fn first_focus_stop(widget: &dyn Widget) -> Option<NodeId> {
    if let Some(&stop) = widget.focus_stops().first() {
        return Some(stop);
    }
    for child in widget.children() {
        if let Some(stop) = first_focus_stop(child) {
            return Some(stop);
        }
    }
    None
}

/// `scroll_dialogs_for_focus` lets every dialog keep the focus target in view, as
/// `DialogSheet::ensure_focused_visible` decides with `reveal`. It reports whether any scrolled.
pub(crate) fn scroll_dialogs_for_focus(
    widget: &mut dyn Widget,
    snap: &A11ySnapshot,
    id_map: &NodeIdMap,
    focused: NodeId,
    reveal: Reveal,
) -> bool {
    let mut offsets = Offsets::default();
    offsets.reveal(widget, snap, id_map, focused, reveal);
    !offsets.0.is_empty()
}

/// The snapshot still has the old geometry. Move only descendants of
/// scrolled containers, since the viewport and adjacent hints can stay put.
#[derive(Default)]
pub(super) struct Offsets(Vec<(NodeId, f32)>);

impl Offsets {
    fn reveal(
        &mut self,
        widget: &mut dyn Widget,
        snap: &A11ySnapshot,
        ids: &NodeIdMap,
        focused: NodeId,
        mode: Reveal,
    ) {
        for child in widget.children_mut() {
            self.reveal(child, snap, ids, focused, mode);
        }
        if let Some(d) = (widget as &mut dyn Any).downcast_mut::<Dialog>() {
            let before = d.scroll_offset();
            if d.sheet
                .ensure_focused_visible(snap, ids, focused, mode, self)
            {
                self.0
                    .push((ids.resolve_live(d.sheet.id), before - d.scroll_offset()));
            }
        }
        if let Some(pane) = (widget as &mut dyn Any).downcast_mut::<super::ScrollPane>() {
            let shift = pane.reveal(snap, ids, focused, mode, self);
            if shift != 0.0 {
                self.0.push((ids.resolve_live(pane.id()), shift));
            }
        }
    }

    pub(super) fn bounds(&self, snap: &A11ySnapshot, node: &crate::A11yNode) -> Rect {
        let mut rect = node.bounds;
        for &(container, shift) in &self.0 {
            if container != node.id && is_descendant_or_self(snap, node.id, container) {
                rect.y += shift;
            }
        }
        rect
    }
}

pub(super) fn is_descendant_or_self(snap: &A11ySnapshot, mut node_id: NodeId, anc: NodeId) -> bool {
    let mut hops = 0_usize;
    while hops <= snap.nodes.len() {
        if node_id == anc {
            return true;
        }
        let Some(parent) = snap.node(node_id).and_then(|n| n.parent) else {
            return false;
        };
        node_id = parent;
        hops += 1;
    }
    false
}

pub(super) fn scroll_to_keep_visible(
    scroll_y: f32,
    viewport_h: f32,
    max_scroll: f32,
    target: Rect,
) -> f32 {
    if max_scroll <= 0.0 || viewport_h <= 0.0 || !target.origin().is_finite() {
        return 0.0;
    }
    // The margin shrinks to the spare room, so a target that fits the viewport never clips.
    let margin = FOCUS_SCROLL_MARGIN.min(((viewport_h - target.h) * 0.5).max(0.0));
    let top = (target.y - margin).max(0.0);
    let bottom = target.bottom() + margin;
    let next = if bottom - top > viewport_h {
        if top <= scroll_y && bottom >= scroll_y + viewport_h {
            scroll_y
        } else {
            top
        }
    } else if top < scroll_y {
        top
    } else if bottom > scroll_y + viewport_h {
        bottom - viewport_h
    } else {
        scroll_y
    };
    next.clamp(0.0, max_scroll)
}

pub(super) fn paint_scrollbar(cx: &mut PaintCx, viewport: Rect, scroll_y: f32, content_h: f32) {
    if content_h <= viewport.h || viewport.is_empty() {
        return;
    }
    let ratio = (viewport.h / content_h).clamp(0.0, 1.0);
    let thumb_h = (viewport.h * ratio).max(SCROLLBAR_MIN_H).min(viewport.h);
    let max_scroll = (content_h - viewport.h).max(1.0);
    let travel = (viewport.h - thumb_h).max(0.0);
    let thumb_y = viewport.y + travel * (scroll_y / max_scroll).clamp(0.0, 1.0);
    let x = (viewport.right() - SCROLLBAR_W - 2.0).max(viewport.x);
    let thumb = Rect::new(x, thumb_y, SCROLLBAR_W, thumb_h);
    cx.fill_rounded_rect(thumb, CORNER_RADIUS * 0.5, cx.theme().muted_text);
}
