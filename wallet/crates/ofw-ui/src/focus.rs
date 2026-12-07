//! This module manages Tab focus order, focus movement and focus ring rendering.

use std::collections::{BTreeMap, BTreeSet};

use ofw_raster::{fill_rect, Canvas, Color, Rect as DeviceRect};

use crate::access::{A11yNode, A11ySnapshot, NodeId, NodeIdMap, States};
use crate::access_relations::owned_subtree;
use crate::geometry::Rect;
use crate::theme::{FocusRingStyle, Theme, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH};
use crate::widget::Widget;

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
    /// time the window locks or unlocks.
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
    scope: Option<&BTreeSet<NodeId>>,
    id_map: &NodeIdMap,
    order: &mut Vec<NodeId>,
) {
    let stops = widget.focus_stops();
    if !stops.is_empty() && holds_its_stops(widget, snapshot, scope, id_map) {
        for raw_id in stops {
            let id = id_map.resolve_live(raw_id);
            if is_focus_allowed(id, snapshot, scope) && !order.contains(&id) {
                order.push(id);
            }
        }
    }
    for child in widget.children() {
        walk_focus(child, snapshot, scope, id_map, order);
    }
}

/// `holds_its_stops` reports whether `widget`'s stops may take focus. Every stop sits inside the
/// widget's own node, so the stops count only while that node is published, neither disabled nor
/// inaccessible, and, under a modal, inside the modal. Keys skip a widget whose node is disabled
/// or inaccessible, so a stop there would hold focus but take no keys.
fn holds_its_stops(
    widget: &dyn Widget,
    snapshot: Option<&A11ySnapshot>,
    scope: Option<&BTreeSet<NodeId>>,
    id_map: &NodeIdMap,
) -> bool {
    let own = id_map.resolve_live(widget.id());
    scope.is_none_or(|inside| inside.contains(&own))
        && snapshot.is_none_or(|snap| snap.node(own).is_some_and(is_enabled_node))
}

fn is_enabled_node(node: &A11yNode) -> bool {
    !node.states.contains(States::DISABLED) && !node.states.contains(States::INACCESSIBLE)
}

fn is_focus_allowed(
    id: NodeId,
    snapshot: Option<&A11ySnapshot>,
    scope: Option<&BTreeSet<NodeId>>,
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
    node.states.contains(States::FOCUSABLE) && is_enabled_node(node)
}

/// `modal_scope` lists the node ids inside the open modal, or gives `None` when none is open.
pub(crate) fn modal_scope(snapshot: &A11ySnapshot) -> Option<BTreeSet<NodeId>> {
    let modal = snapshot
        .nodes
        .iter()
        .rev()
        .find(|node| node.states.contains(States::MODAL))?;
    let index: BTreeMap<NodeId, &A11yNode> = snapshot.nodes.iter().map(|n| (n.id, n)).collect();
    Some(owned_subtree(&index, modal.id))
}

/// `ModalReach` records which widgets input may reach while a modal is open. Keys reach only the
/// widgets inside the modal: each widget whose own node lies in the modal, and the widgets below
/// it, except a widget whose own node the modal hides. Pointer events also pass through the
/// ancestors of those widgets, because containers route them by position. A modal node that no
/// widget id matches leaves both sets empty, so input fails closed instead of reaching the
/// background.
pub(crate) struct ModalReach {
    inside: BTreeSet<NodeId>,
    around: BTreeSet<NodeId>,
}

impl ModalReach {
    /// `takes_keys` reports whether keyboard input may reach the widget with live id `id`.
    pub(crate) fn takes_keys(&self, id: NodeId) -> bool {
        self.inside.contains(&id)
    }

    /// `routes_pointer` reports whether pointer input may reach the widget with live id `id`.
    pub(crate) fn routes_pointer(&self, id: NodeId) -> bool {
        self.inside.contains(&id) || self.around.contains(&id)
    }
}

/// `modal_reach` gives the reach of the open modal, or `None` when no modal is open.
pub(crate) fn modal_reach(
    root: &dyn Widget,
    snapshot: &A11ySnapshot,
    id_map: &NodeIdMap,
) -> Option<ModalReach> {
    let scan = ReachScan {
        modal: modal_scope(snapshot)?,
        hidden: snapshot
            .nodes
            .iter()
            .filter(|n| n.states.contains(States::INACCESSIBLE))
            .map(|n| n.id)
            .collect(),
        id_map,
    };
    let mut reach = ModalReach {
        inside: BTreeSet::new(),
        around: BTreeSet::new(),
    };
    let _ = collect_reach(root, &scan, false, &mut reach);
    Some(reach)
}

struct ReachScan<'a> {
    modal: BTreeSet<NodeId>,
    hidden: BTreeSet<NodeId>,
    id_map: &'a NodeIdMap,
}

fn collect_reach(
    widget: &dyn Widget,
    scan: &ReachScan,
    within: bool,
    reach: &mut ModalReach,
) -> bool {
    let id = scan.id_map.resolve_live(widget.id());
    let within = (within || scan.modal.contains(&id)) && !scan.hidden.contains(&id);
    let mut reaches = within;
    for child in widget.children() {
        reaches |= collect_reach(child, scan, within, reach);
    }
    if within {
        reach.inside.insert(id);
    } else if reaches {
        reach.around.insert(id);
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
