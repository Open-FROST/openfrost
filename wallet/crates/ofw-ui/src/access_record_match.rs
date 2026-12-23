//! This module rolls back unwound build records, clears collided node ownership and matches
//! widgets across builds by slot path and live widget id.

use std::collections::{BTreeMap, BTreeSet};

use super::Records;
use crate::access_id::{NodeId, NodeIdMap};

impl Records {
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
                let _ = self.speech.remove(&live);
            }
        }
    }

    /// `clear_collided` drops collided node ids from `publisher` and `declarer`.
    pub(crate) fn clear_collided(&mut self, collided: &BTreeSet<NodeId>) {
        for id in collided {
            let _ = self.publisher.remove(id);
            let _ = self.speech.remove(id);
            let _ = self.declarer.remove(id);
        }
    }

    /// `find_live` names the record of the widget whose id resolves to the live id of `raw`.
    pub(crate) fn find_live(&self, raw: NodeId, id_map: &NodeIdMap) -> Option<usize> {
        let live = id_map.resolve_live(raw);
        self.widgets
            .iter()
            .position(|record| id_map.resolve_live(record.raw) == live)
    }

    // A wrapper can declare a stop for the field that publishes it. The
    // wrapper routes keys, but the field paints and owns the composition.
    pub(crate) fn focus_target(&self, live: NodeId) -> Option<usize> {
        self.field_publisher(self.publisher(live))
            .or_else(|| self.owner(live))
    }

    fn field_publisher(&self, publisher: Option<usize>) -> Option<usize> {
        publisher.filter(|&index| {
            self.get(index)
                .is_some_and(|record| record.type_id == std::any::TypeId::of::<crate::TextField>())
        })
    }

    /// Resolve the composition target across changes of live id under a lock.
    pub(crate) fn focus_target_live(&self, live: NodeId, id_map: &NodeIdMap) -> Option<usize> {
        let hit = |map: &BTreeMap<NodeId, usize>| {
            map.iter()
                .find(|(&id, _)| id_map.resolve_live(id) == live)
                .map(|(_, &index)| index)
        };
        let publisher = hit(&self.publisher);
        self.field_publisher(publisher)
            .or_else(|| hit(&self.declarer))
            .or(publisher)
    }

    /// `match_from` locates the widget `target` names in `other` by slot path, concrete type and
    /// live ids.
    pub(crate) fn match_from(
        &self,
        other: &Records,
        target: usize,
        id_map: &NodeIdMap,
    ) -> Option<usize> {
        let path = other.path(target);
        let (&first, rest) = path.split_first()?;
        let same = |cur: usize, prev: usize| {
            self.get(cur).zip(other.get(prev)).is_some_and(|(a, b)| {
                a.type_id == b.type_id && id_map.resolve_live(a.raw) == id_map.resolve_live(b.raw)
            })
        };
        if !same(0, first) {
            return None;
        }
        let (mut prev, mut cur) = (first, 0);
        for &next_other in rest {
            let next = self.at_slot(cur, other.slot(prev, next_other)?)?;
            if !same(next, next_other) {
                return None;
            }
            (prev, cur) = (next_other, next);
        }
        Some(cur)
    }
}
