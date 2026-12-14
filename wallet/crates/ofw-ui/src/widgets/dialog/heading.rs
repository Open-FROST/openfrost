//! This module lets an open [`super::Dialog`] offer its heading as a focus stop when the focus
//! order holds no stop inside its sheet.

use std::any::Any;

use super::scroll::is_descendant_or_self;
use super::sheet::DialogSheet;
use super::Dialog;
use crate::access::{A11ySnapshot, NodeId, NodeIdMap, States};
use crate::widget::Widget;

/// `offer_fallback_headings` makes the heading of each open dialog whose sheet holds none of the
/// stops `stops` lists a focus stop of `snap`. `stops` is the code that builds the focus order, so
/// the order's own rules decide the fallback, after the seal and alias resolution. A dialog inside
/// another decides first, so its heading counts as a stop of the dialog around it.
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
        if !self.open {
            return;
        }
        let sheet = id_map.resolve_live(self.id);
        if stops(snap)
            .iter()
            .any(|&s| is_descendant_or_self(snap, s, sheet))
        {
            return;
        }
        let heading = id_map.resolve_live(self.heading_id);
        let Some(node) = snap.nodes.iter_mut().find(|n| n.id == heading) else {
            return;
        };
        node.states.insert(States::FOCUSABLE);
        node.actions.focus = true;
        self.heading_focusable.set(true);
    }
}
