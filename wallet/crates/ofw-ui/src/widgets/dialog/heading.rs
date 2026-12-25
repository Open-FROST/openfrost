//! This module lets an open [`super::Dialog`] offer its heading as a focus stop when the focus
//! order holds no stop inside its sheet.

use std::any::Any;

use super::scroll::is_descendant_or_self;
use super::sheet::DialogSheet;
use super::Dialog;
use crate::access::{A11yNode, A11ySnapshot, NodeId, NodeIdMap, States};
use crate::focus::{is_active_modal, modal_scope};
use crate::widget::Widget;

/// `offer_fallback_headings` makes the heading of each open dialog whose sheet holds none of the
/// stops `stops` lists a focus stop of `snap`, when the heading is inside the open modal's scope.
/// `stops` is the code that builds the focus order, so the order's own rules decide the fallback,
/// after the seal and alias resolution. A dialog with an open dialog in its own sheet offers none,
/// because the inner sheet is then the open modal.
pub(crate) fn offer_fallback_headings(
    widget: &dyn Widget,
    snap: &mut A11ySnapshot,
    id_map: &NodeIdMap,
    stops: &dyn Fn(&A11ySnapshot) -> Vec<NodeId>,
) {
    for child in widget.children() {
        offer_fallback_headings(child, snap, id_map, stops);
    }
    if let Some(dlg) = (widget as &dyn Any).downcast_ref::<Dialog>() {
        dlg.sheet.offer_heading(snap, id_map, stops);
    }
}

impl DialogSheet {
    fn offer_heading(
        &self,
        snap: &mut A11ySnapshot,
        id_map: &NodeIdMap,
        stops: &dyn Fn(&A11ySnapshot) -> Vec<NodeId>,
    ) {
        let heading = id_map.resolve_live(self.heading_id);
        let sheet = id_map.resolve_live(self.id);
        if !self.open || !is_active_modal(snap, sheet) || !is_offerable(snap, heading) {
            return;
        }
        if stops(snap)
            .iter()
            .any(|&s| is_descendant_or_self(snap, s, sheet))
        {
            return;
        }
        let Some(node) = snap.nodes.iter_mut().find(|n| n.id == heading) else {
            return;
        };
        node.states.insert(States::FOCUSABLE);
        node.actions.focus = true;
        self.heading_focusable.set(true);
    }
}

/// `is_offerable` reports whether the heading `id` may become a stop: it is in the snapshot,
/// inside the open modal's scope, and neither disabled nor inaccessible. A dialog that another
/// modal covers thus offers none, as modal isolation hid its heading.
fn is_offerable(snap: &A11ySnapshot, id: NodeId) -> bool {
    let in_scope = modal_scope(snap).is_none_or(|ids| ids.contains(&id));
    let blocked = |n: &A11yNode| {
        n.states.contains(States::DISABLED) || n.states.contains(States::INACCESSIBLE)
    };
    in_scope && snap.node(id).is_some_and(|n| !blocked(n))
}
