//! This module decides which widgets input may reach while a modal is open. A widget is inside the
//! modal only through the nodes it published, so no id it holds lets it in.

use std::collections::BTreeSet;

use crate::access::{A11ySnapshot, NodeId, NodeIdMap, States};
use crate::access_builder::Publication;
use crate::focus::modal_scope;
use crate::widget::Widget;

/// `ModalReach` records which widgets input may reach while a modal is open. It names each widget
/// by its own raw id, the id its publications carry. A widget is inside the modal when it
/// published a node in the modal's scope, or when it sits below such a widget in the widget tree.
/// A widget whose own node the modal hides stays outside, and so do the widgets below it. Keys
/// reach only the widgets inside. Pointer events also pass through the ancestors of those
/// widgets, because containers route them by position.
pub(crate) struct ModalReach {
    inside: BTreeSet<NodeId>,
    around: BTreeSet<NodeId>,
}

impl ModalReach {
    /// `takes_keys` reports whether keyboard input may reach the widget with raw id `widget`.
    pub(crate) fn takes_keys(&self, widget: NodeId) -> bool {
        self.inside.contains(&widget)
    }

    /// `routes_pointer` reports whether pointer input may reach the widget with raw id `widget`.
    pub(crate) fn routes_pointer(&self, widget: NodeId) -> bool {
        self.inside.contains(&widget) || self.around.contains(&widget)
    }
}

/// `modal_reach` gives the reach of the open modal, or `None` when no modal is open.
/// `publications` records which widget published each node of `snapshot`. An id a widget holds,
/// even one that resolves to a node in the modal, never puts the widget inside.
pub(crate) fn modal_reach(
    root: &dyn Widget,
    snapshot: &A11ySnapshot,
    publications: &[Publication],
    id_map: &NodeIdMap,
) -> Option<ModalReach> {
    let scope = modal_scope(snapshot)?;
    let publishers = publications.iter().filter(|p| scope.contains(&p.live));
    let scan = ReachScan {
        publishers: publishers.map(|p| p.widget).collect(),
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

/// `ReachScan` holds what the reach walk reads: the raw ids of the widgets that published a node
/// in the modal's scope, and the ids of the nodes the modal hides.
struct ReachScan<'a> {
    publishers: BTreeSet<NodeId>,
    hidden: BTreeSet<NodeId>,
    id_map: &'a NodeIdMap,
}

/// `collect_reach` sorts `widget` and the widgets below it into `reach`. It reports whether a
/// widget at or below `widget` is inside the modal.
fn collect_reach(
    widget: &dyn Widget,
    scan: &ReachScan,
    within: bool,
    reach: &mut ModalReach,
) -> bool {
    let raw = widget.id();
    let own_node = scan.id_map.resolve_live(raw);
    let within = (within || scan.publishers.contains(&raw)) && !scan.hidden.contains(&own_node);
    let mut reaches = within;
    for child in widget.children() {
        reaches |= collect_reach(child, scan, within, reach);
    }
    if within {
        reach.inside.insert(raw);
    } else if reaches {
        reach.around.insert(raw);
    }
    reaches
}
