//! This module manages Tab focus order, focus movement and focus ring rendering.

use std::collections::HashSet;

use ofw_raster::{fill_rect, Canvas, Color, Rect as DeviceRect};

use crate::access::{A11ySnapshot, NodeId, NodeIdMap, States};
use crate::geometry::Rect;
use crate::theme::{FocusRingStyle, Theme, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH};
use crate::widget::Widget;

/// `FocusManager` tracks the single keyboard-focused widget and advances focus in tree order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusManager {
    current: Option<NodeId>,
}

impl FocusManager {
    /// `new` creates a focus manager with no focused widget.
    pub const fn new() -> FocusManager {
        FocusManager { current: None }
    }

    /// `current` returns the currently focused [`NodeId`], if any.
    pub const fn current(&self) -> Option<NodeId> {
        self.current
    }

    /// `set` moves focus to `target` when allowed by `order`, reporting whether focus changed.
    pub fn set(&mut self, target: Option<NodeId>, order: &[NodeId]) -> bool {
        let next = match target {
            Some(id) if order.contains(&id) => Some(id),
            Some(_) => return false,
            None => None,
        };
        let changed = self.current != next;
        self.current = next;
        changed
    }

    /// `advance` moves focus forward or backward through `order` with wraparound.
    pub fn advance(&mut self, order: &[NodeId], backwards: bool) -> bool {
        if order.is_empty() {
            return self.set(None, order);
        }
        let next = match self
            .current
            .and_then(|id| order.iter().position(|x| *x == id))
        {
            Some(index) if backwards => order[(index + order.len() - 1) % order.len()],
            Some(index) => order[(index + 1) % order.len()],
            None if backwards => order[order.len() - 1],
            None => order[0],
        };
        self.set(Some(next), order)
    }

    /// `reconcile` clears focus if the current node vanished from `order`.
    pub fn reconcile(&mut self, order: &[NodeId]) -> bool {
        match self.current {
            Some(id) if !order.contains(&id) => {
                self.current = None;
                true
            }
            _ => false,
        }
    }
}

pub(crate) fn collect_focus_order(
    root: &dyn Widget,
    snapshot: Option<&A11ySnapshot>,
    id_map: &NodeIdMap,
) -> Vec<NodeId> {
    let scope = snapshot.and_then(modal_scope);
    let mut order = Vec::new();
    walk_focus(root, snapshot, scope.as_ref(), id_map, &mut order);
    order
}

fn walk_focus(
    widget: &dyn Widget,
    snapshot: Option<&A11ySnapshot>,
    scope: Option<&HashSet<NodeId>>,
    id_map: &NodeIdMap,
    order: &mut Vec<NodeId>,
) {
    let id = id_map.resolve_live(widget.id());
    if widget.focusable() && is_focus_allowed(id, snapshot, scope) && !order.contains(&id) {
        order.push(id);
    }
    for child in widget.children() {
        walk_focus(child, snapshot, scope, id_map, order);
    }
}

fn is_focus_allowed(
    id: NodeId,
    snapshot: Option<&A11ySnapshot>,
    scope: Option<&HashSet<NodeId>>,
) -> bool {
    if let Some(allowed) = scope {
        if !allowed.contains(&id) {
            return false;
        }
    }
    let Some(snap) = snapshot else {
        return true;
    };
    let Some(node) = snap.node(id) else {
        return false;
    };
    node.states.contains(States::FOCUSABLE)
        && !node.states.contains(States::DISABLED)
        && !node.states.contains(States::INACCESSIBLE)
}

pub(crate) fn modal_scope(snapshot: &A11ySnapshot) -> Option<HashSet<NodeId>> {
    let modal = snapshot
        .nodes
        .iter()
        .rev()
        .find(|node| node.states.contains(States::MODAL))?;
    let mut allowed = HashSet::new();
    let mut stack = vec![modal.id];
    while let Some(id) = stack.pop() {
        if allowed.insert(id) {
            if let Some(node) = snapshot.node(id) {
                stack.extend(node.children.iter().copied());
            }
        }
    }
    Some(allowed)
}

/// `modal_widgets` lists the live ids of the widgets input may reach while a modal is open: every
/// widget whose own node lies inside the modal, the widgets below it, and their ancestors. It
/// gives `None` when no modal is open. A modal node that no widget id matches leaves the set
/// empty, so input fails closed instead of reaching the background.
pub(crate) fn modal_widgets(
    root: &dyn Widget,
    snapshot: &A11ySnapshot,
    id_map: &NodeIdMap,
) -> Option<HashSet<NodeId>> {
    let scope = modal_scope(snapshot)?;
    let mut allowed = HashSet::new();
    let _ = collect_modal_widgets(root, &scope, id_map, false, &mut allowed);
    Some(allowed)
}

fn collect_modal_widgets(
    widget: &dyn Widget,
    scope: &HashSet<NodeId>,
    id_map: &NodeIdMap,
    within: bool,
    allowed: &mut HashSet<NodeId>,
) -> bool {
    let id = id_map.resolve_live(widget.id());
    let within = within || scope.contains(&id);
    let mut reaches = within;
    for child in widget.children() {
        reaches |= collect_modal_widgets(child, scope, id_map, within, allowed);
    }
    if reaches {
        allowed.insert(id);
    }
    reaches
}

pub(crate) fn paint_focus_ring(
    canvas: &mut Canvas,
    rect: Rect,
    scale: f32,
    theme: &Theme,
    style: FocusRingStyle,
) {
    if rect.is_empty() || !scale.is_finite() || scale <= 0.0 {
        return;
    }
    let control = rect.to_device(scale);
    let separation = rect.outset(FOCUS_SEPARATION_WIDTH).to_device(scale);
    let outer = rect
        .outset(FOCUS_SEPARATION_WIDTH + FOCUS_RING_WIDTH)
        .to_device(scale);
    let (outer_color, sep_color) = theme.focus_colors(style);
    fill_band(canvas, separation, control, sep_color);
    fill_band(canvas, outer, separation, outer_color);
}

/// `fill_band` fills the frame between `outer` and `inner`. Both rectangles have rounded device
/// edges, so each side of the band covers whole pixels at any scale and never reaches inside
/// `inner`. A side can be one pixel wider than the opposite side at a fractional scale.
fn fill_band(canvas: &mut Canvas, outer: DeviceRect, inner: DeviceRect, color: Color) {
    let (outer_right, outer_bottom) = (outer.x + outer.w, outer.y + outer.h);
    let (inner_right, inner_bottom) = (inner.x + inner.w, inner.y + inner.h);
    let sides = [
        DeviceRect::new(outer.x, outer.y, outer.w, inner.y - outer.y),
        DeviceRect::new(outer.x, inner_bottom, outer.w, outer_bottom - inner_bottom),
        DeviceRect::new(outer.x, inner.y, inner.x - outer.x, inner.h),
        DeviceRect::new(inner_right, inner.y, outer_right - inner_right, inner.h),
    ];
    for side in sides.into_iter().filter(|s| s.w > 0.0 && s.h > 0.0) {
        fill_rect(canvas, side, color);
    }
}
