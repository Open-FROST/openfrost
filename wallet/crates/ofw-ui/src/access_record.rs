//! This module defines [`Records`], what one build knows of each widget it placed: the nodes the
//! widget published, the node it was placed under, and the focus stops it declared.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::A11yNode;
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
    /// These are the live ids of the nodes the widget published, in order. `first_published`
    /// gives the first of them that the seal left.
    pub(crate) own: Vec<NodeId>,
    /// This id names the node open where the widget was placed. A widget placed at the top of the
    /// tree has none.
    pub(crate) anchor: Option<NodeId>,
    /// These are the widget's focus stops, as live ids of the build.
    pub(crate) stops: Vec<NodeId>,
    /// This flag tells whether the widget's build and all its unplaced children finished.
    pub(crate) completed: bool,
}

/// `Records` holds a [`WidgetRecord`] for each widget one build placed, the root first. It maps
/// each node the build published to its publisher, and each focus stop to the widget that keys
/// for it go to.
#[derive(Clone, Debug, Default)]
pub(crate) struct Records {
    widgets: Vec<WidgetRecord>,
    publisher: BTreeMap<NodeId, usize>,
    declarer: BTreeMap<NodeId, usize>,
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
        let _ = self.publisher.insert(live, index);
    }

    /// `complete` marks the widget `index` names as finished in this build.
    pub(crate) fn complete(&mut self, index: usize) {
        if let Some(record) = self.widgets.get_mut(index) {
            record.completed = true;
        }
    }

    /// `is_completed` reports whether the widget `index` names finished its build.
    pub(crate) fn is_completed(&self, index: usize) -> bool {
        self.get(index).is_some_and(|record| record.completed)
    }

    /// `rollback` drops every record added since `len` and clears the parent's child slot.
    pub(crate) fn rollback(&mut self, len: usize, parent: Option<(usize, usize)>) {
        if let Some((parent, slot)) = parent {
            if let Some(kid) = self
                .widgets
                .get_mut(parent)
                .and_then(|record| record.kids.get_mut(slot))
            {
                *kid = None;
            }
        }
        for record in self.widgets.drain(len..) {
            for live in record.own {
                let _ = self.publisher.remove(&live);
            }
        }
    }

    /// `seal_stops` turns each widget's focus stops into live ids of the build, and records the
    /// widget that keys for each stop go to. That is the first widget in tree order that declares
    /// it, so a container that declares a stop of its child takes the keys before the child. A
    /// widget declares a stop only when it holds the stop's publisher. A stray stop on another
    /// widget's node, or on a node no widget published, names nothing, so no input for that id goes
    /// to it. `stops_stay_below` still locks the window on the stray stop.
    pub(crate) fn seal_stops(&mut self, id_map: &NodeIdMap) {
        for index in self.preorder() {
            for slot in 0..self.widgets[index].stops.len() {
                let stop = id_map.resolve_live(self.widgets[index].stops[slot]);
                self.widgets[index].stops[slot] = stop;
                if self.publisher(stop).is_some_and(|p| self.holds(index, p)) {
                    let _ = self.declarer.entry(stop).or_insert(index);
                }
            }
        }
    }

    /// `stops_stay_below` reports whether each focus stop that names a published node names one
    /// that its widget, or a widget below it, published. A stop on any other node would hand that
    /// node's keys to a widget that knows nothing of it, so a build that has one locks the window.
    /// A stop on a node no widget published names nothing and takes no focus.
    pub(crate) fn stops_stay_below(&self) -> bool {
        let below = |index: usize, stop: &NodeId| {
            self.publisher(*stop)
                .is_none_or(|publisher| self.holds(index, publisher))
        };
        let mut stops = self.widgets.iter().enumerate();
        stops.all(|(index, record)| record.stops.iter().all(|stop| below(index, stop)))
    }

    /// `get` gives the record at `index`.
    pub(crate) fn get(&self, index: usize) -> Option<&WidgetRecord> {
        self.widgets.get(index)
    }

    /// `iter` walks the records in the order the build placed their widgets.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &WidgetRecord> {
        self.widgets.iter()
    }

    /// `len` counts the records.
    pub(crate) fn len(&self) -> usize {
        self.widgets.len()
    }

    /// `raw` gives the raw id the widget `index` names answered during the build.
    pub(crate) fn raw(&self, index: usize) -> Option<NodeId> {
        self.get(index).map(|record| record.raw)
    }

    /// `first_published` gives the first node of the widget `index` names that `published`
    /// finds. With the snapshot's lookup, that is the first own node the seal left. The reach and
    /// the key delivery both read it, so a widget takes keys at the node that decided it may.
    pub(crate) fn first_published<'n>(
        &self,
        index: usize,
        published: impl Fn(NodeId) -> Option<&'n A11yNode>,
    ) -> Option<&'n A11yNode> {
        self.get(index)?.own.iter().find_map(|&id| published(id))
    }

    /// `find` names the record of the widget whose raw id is `raw`.
    pub(crate) fn find(&self, raw: NodeId) -> Option<usize> {
        self.widgets.iter().position(|record| record.raw == raw)
    }

    /// `find_live` names the record of the widget whose id resolves to the live id of `raw`.
    pub(crate) fn find_live(&self, raw: NodeId, id_map: &NodeIdMap) -> Option<usize> {
        let live = id_map.resolve_live(raw);
        self.widgets
            .iter()
            .position(|record| id_map.resolve_live(record.raw) == live)
    }

    /// `publisher` names the record of the widget that published the node `live`.
    pub(crate) fn publisher(&self, live: NodeId) -> Option<usize> {
        self.publisher.get(&live).copied()
    }

    /// `owner` names the record of the widget that input for the node `live` goes to: the widget
    /// that declares it as a focus stop, or else the widget that published it.
    pub(crate) fn owner(&self, live: NodeId) -> Option<usize> {
        let declarer = self.declarer.get(&live).copied();
        declarer.or_else(|| self.publisher(live))
    }

    /// `declares` reports whether keys for the stop `live` go to the widget `index` names.
    pub(crate) fn declares(&self, index: usize, live: NodeId) -> bool {
        self.declarer.get(&live) == Some(&index)
    }

    /// `touches` reports whether the widget `index` names published one of `nodes`, declares a
    /// focus stop on one, or was placed under one.
    pub(crate) fn touches(&self, index: usize, nodes: &BTreeSet<NodeId>) -> bool {
        let Some(record) = self.get(index) else {
            return false;
        };
        let hit = |id: &NodeId| nodes.contains(id);
        let anchored = record.anchor.as_ref().is_some_and(hit);
        record.own.iter().any(hit) || record.stops.iter().any(hit) || anchored
    }

    /// `placed` reports whether the build completed the widget at the end of `chain`, the raw ids
    /// of the widgets from the root down. `slots` gives the slot of each widget after the root
    /// among its parent's children, and each step checks the raw id there.
    pub(crate) fn placed(&self, chain: &[NodeId], slots: &[usize]) -> bool {
        let Some((&root, rest)) = chain.split_first() else {
            return false;
        };
        let walk = rest.iter().zip(slots).try_fold(0, |index, (&raw, &slot)| {
            self.at_slot(index, slot)
                .filter(|&kid| self.raw(kid) == Some(raw))
        });
        self.raw(0) == Some(root)
            && rest.len() == slots.len()
            && walk.is_some_and(|idx| self.is_completed(idx))
    }

    /// `slot` gives the slot of `children` in which the widget `parent` names placed `kid`.
    pub(crate) fn slot(&self, parent: usize, kid: usize) -> Option<usize> {
        let kids = &self.widgets.get(parent)?.kids;
        kids.iter().position(|&placed| placed == Some(kid))
    }

    /// `at_slot` names the record of the child the widget `parent` names placed in `slot`.
    pub(crate) fn at_slot(&self, parent: usize, slot: usize) -> Option<usize> {
        self.widgets.get(parent)?.kids.get(slot).copied().flatten()
    }

    /// `path` lists the records from the root down to `index`, both included.
    pub(crate) fn path(&self, index: usize) -> Vec<usize> {
        let mut path: Vec<usize> = self.chain(index).collect();
        path.reverse();
        path
    }

    /// `holds` reports whether `inner` is `outer` or a widget below it.
    pub(crate) fn holds(&self, outer: usize, inner: usize) -> bool {
        self.chain(inner).any(|index| index == outer)
    }

    /// `chain` walks from `index` up to the root, both included.
    pub(crate) fn chain(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let start = (index < self.widgets.len()).then_some(index);
        std::iter::successors(start, |&index| self.widgets[index].parent)
    }

    /// `preorder` lists the records in tree order: each widget before its children, and the
    /// children in the order `children` listed them.
    pub(crate) fn preorder(&self) -> Vec<usize> {
        let mut order = Vec::with_capacity(self.widgets.len());
        let mut pending: Vec<usize> = (!self.widgets.is_empty())
            .then_some(0)
            .into_iter()
            .collect();
        while let Some(index) = pending.pop() {
            order.push(index);
            pending.extend(self.widgets[index].kids.iter().rev().flatten());
        }
        order
    }
}
