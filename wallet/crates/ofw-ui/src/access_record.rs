//! This module defines [`Records`], what one build knows of each widget it placed: the nodes the
//! widget published, the node it was placed under, and the focus stops it declared.

use crate::access_id::{NodeId, NodeIdMap};

#[cfg(test)]
#[path = "access_record_tests.rs"]
mod tests;

/// `WidgetRecord` is what one build knows of one widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WidgetRecord {
    /// This id is the raw id the widget answered during the build.
    pub(crate) raw: NodeId,
    /// This index names the record of the widget that placed this one. The root has none.
    pub(crate) parent: Option<usize>,
    /// These indexes name the records of the widget's children, in the order `children` listed
    /// them. A child whose build never started, because a build above it unwound, has none.
    pub(crate) kids: Vec<Option<usize>>,
    /// These are the live ids of the nodes the widget published, in order. The first is its top
    /// node.
    pub(crate) own: Vec<NodeId>,
    /// This id names the node open where the widget was placed. A widget placed at the top of the
    /// tree has none.
    pub(crate) anchor: Option<NodeId>,
    /// These are the widget's focus stops, as live ids of the build.
    pub(crate) stops: Vec<NodeId>,
}

/// `Records` holds a [`WidgetRecord`] for each widget one build placed, the root first.
#[derive(Clone, Debug, Default)]
pub(crate) struct Records {
    widgets: Vec<WidgetRecord>,
}

impl Records {
    /// `enter` records a widget that the widget `parent` records placed in its child slot. It
    /// returns the index of the new record.
    pub(crate) fn enter(&mut self, parent: Option<(usize, usize)>, record: WidgetRecord) -> usize {
        let index = self.widgets.len();
        if let Some((parent, slot)) = parent {
            if let Some(kid) = self.widgets[parent].kids.get_mut(slot) {
                *kid = Some(index);
            }
        }
        self.widgets.push(WidgetRecord {
            parent: parent.map(|(parent, _)| parent),
            ..record
        });
        index
    }

    /// `publish` records that the widget `index` names published the node `live`.
    pub(crate) fn publish(&mut self, index: usize, live: NodeId) {
        self.widgets[index].own.push(live);
    }

    /// `seal_stops` turns each widget's focus stops into live ids of the build.
    pub(crate) fn seal_stops(&mut self, id_map: &NodeIdMap) {
        for stop in self.widgets.iter_mut().flat_map(|w| &mut w.stops) {
            *stop = id_map.resolve_live(*stop);
        }
    }

    /// `get` gives the record at `index`.
    pub(crate) fn get(&self, index: usize) -> Option<&WidgetRecord> {
        self.widgets.get(index)
    }

    /// `iter` walks the records in the order the build placed their widgets.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &WidgetRecord> {
        self.widgets.iter()
    }
}
