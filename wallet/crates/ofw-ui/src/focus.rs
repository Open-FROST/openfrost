//! This module manages Tab focus order, focus movement and focus ring rendering.

use std::collections::{BTreeMap, BTreeSet};

use ofw_raster::{fill_rect, Canvas, Color, Rect as DeviceRect};

use crate::access::{A11yNode, A11ySnapshot, NodeId, States};
use crate::access_record::Records;
use crate::access_relations::owned_subtree;
use crate::app_reach::Reach;
use crate::geometry::Rect;
use crate::theme::{FocusRingStyle, Theme, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH};

/// `FocusManager` tracks the single keyboard-focused widget and advances focus in tree order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusManager {
    current: Option<NodeId>,
    changes: u64,
}

impl FocusManager {
    /// `new` creates a focus manager with no focused widget.
    pub const fn new() -> FocusManager {
        FocusManager {
            current: None,
            changes: 0,
        }
    }

    /// `current` returns the currently focused [`NodeId`], if any.
    pub const fn current(&self) -> Option<NodeId> {
        self.current
    }

    /// `changes` counts focus changes. The count grows each time focus moves or clears, each time
    /// `App` publishes the focused node with a role that turns the node secure or plain, and each
    /// time the window locks or unlocks. A new modal opening that reuses the same secure
    /// focus id also counts.
    pub const fn changes(&self) -> u64 {
        self.changes
    }

    /// `count_change` records a focus change that leaves the focused node in place.
    pub(crate) fn count_change(&mut self) {
        self.changes = self.changes.wrapping_add(1);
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
        if changed {
            self.count_change();
        }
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
                self.count_change();
                true
            }
            _ => false,
        }
    }
}

/// `collect_focus_order` lists the focus stops keys may reach, in tree order. A widget's stops
/// count only while the widget takes keys, as `reach` says, and only the stops whose keys go to
/// it. A stop counts only while its node is focusable, enabled, accessible and inside any open
/// modal.
pub(crate) fn collect_focus_order(
    records: &Records,
    reach: &Reach,
    snapshot: &A11ySnapshot,
) -> Vec<NodeId> {
    collect_stops_within(records, reach, snapshot, &modal_scope(snapshot))
}

/// `collect_stops_within` lists the stops `collect_focus_order` would list if `scope` held the
/// open modal's ids. With no scope it limits no stop to a modal's ids.
pub(crate) fn collect_stops_within(
    records: &Records,
    reach: &Reach,
    snapshot: &A11ySnapshot,
    scope: &Option<BTreeSet<NodeId>>,
) -> Vec<NodeId> {
    let mut order = Vec::new();
    for index in records.preorder() {
        let Some(record) = records.get(index).filter(|_| reach.takes_keys(index)) else {
            continue;
        };
        for &id in &record.stops {
            let allowed = records.declares(index, id) && is_focus_allowed(id, snapshot, scope);
            if allowed && !order.contains(&id) {
                order.push(id);
            }
        }
    }
    order
}

fn is_enabled_node(node: &A11yNode) -> bool {
    !node.states.contains(States::DISABLED) && !node.states.contains(States::INACCESSIBLE)
}

fn is_focus_allowed(id: NodeId, snapshot: &A11ySnapshot, scope: &Option<BTreeSet<NodeId>>) -> bool {
    if scope.as_ref().is_some_and(|inside| !inside.contains(&id)) {
        return false;
    }
    snapshot
        .node(id)
        .is_some_and(|node| node.states.contains(States::FOCUSABLE) && is_enabled_node(node))
}

/// Only the last modal can enter focus. An ineligible top still isolates the tree.
pub(crate) fn is_active_modal(snapshot: &A11ySnapshot, id: NodeId) -> bool {
    !snapshot.locked
        && top_modal(&snapshot.nodes).is_some_and(|node| node.id == id && is_enabled_node(node))
}

fn top_modal(nodes: &[A11yNode]) -> Option<&A11yNode> {
    nodes
        .iter()
        .rev()
        .find(|node| node.states.contains(States::MODAL))
}

/// `modal_scope` lists the node ids inside the open modal, or gives `None` when none is open.
pub(crate) fn modal_scope(snapshot: &A11ySnapshot) -> Option<BTreeSet<NodeId>> {
    modal_scope_of(&snapshot.nodes)
}

/// `modal_scope_of` lists the ids of `nodes` inside their open modal, the last `MODAL` node, or
/// gives `None` when none is open.
pub(crate) fn modal_scope_of(nodes: &[A11yNode]) -> Option<BTreeSet<NodeId>> {
    let modal = top_modal(nodes)?;
    let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    Some(owned_subtree(&index, modal.id))
}

pub(crate) fn paint_focus_ring(
    canvas: &mut Canvas,
    rect: Rect,
    clip: Option<Rect>,
    scale: f32,
    theme: &Theme,
    style: FocusRingStyle,
) {
    if rect.is_empty() || !scale.is_finite() || scale <= 0.0 {
        return;
    }
    if let Some(c) = clip {
        if rect.intersect(c).is_none() {
            return;
        }
        canvas.push_clip(c.to_device(scale));
    }
    let control = rect.to_device(scale);
    let separation = rect.outset(FOCUS_SEPARATION_WIDTH).to_device(scale);
    let outer = rect
        .outset(FOCUS_SEPARATION_WIDTH + FOCUS_RING_WIDTH)
        .to_device(scale);
    let (outer_color, sep_color) = theme.focus_colors(style);
    fill_band(canvas, separation, control, sep_color);
    fill_band(canvas, outer, separation, outer_color);
    if clip.is_some() {
        canvas.pop_clip();
    }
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
