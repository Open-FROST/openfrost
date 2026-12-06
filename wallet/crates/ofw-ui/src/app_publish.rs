//! This module publishes accessibility snapshots for [`App`]: it builds the next tree, applies
//! focus, cleans the explicit events and diffs the result against the published snapshot.

use super::App;
use crate::access::{A11yAction, A11yEvent, A11yResult, A11ySnapshot, NodeId};
use crate::access_diff::diff_snapshots;
use crate::app_a11y::{apply_focus_to_snapshot, build_raw_snapshot, resolve_a11y_focus_target};
use crate::app_dispatch::{drain_widget_queues, push_redraw, translate_menu_effects};
use crate::app_secure::scrub_text_events;
use crate::event::AppEffect;
use crate::focus::collect_focus_order;
use crate::geometry::Point;

/// `Change` carries what one event or update hands to the next published snapshot.
#[derive(Default)]
pub(super) struct Change {
    pub(super) explicit: Vec<A11yEvent>,
    pub(super) focus_request: Option<Option<NodeId>>,
    pub(super) ime_commit: bool,
}

impl App {
    pub(super) fn finish_a11y_action(
        &mut self,
        id: NodeId,
        action: A11yAction,
        result: A11yResult,
        origin: Point,
    ) -> (A11yResult, Vec<AppEffect>) {
        let prev_focus = self.focus.current();
        let mut effects = Vec::new();
        let mut a11y_events = Vec::new();
        let mut focus_request = None;
        drain_widget_queues(
            self.root.as_mut(),
            &mut effects,
            &mut a11y_events,
            &mut focus_request,
        );
        translate_menu_effects(&mut effects, origin);
        self.note_cursor_effects(&effects);
        self.layout_tree();
        let next = self.build_raw_next();
        let order = collect_focus_order(self.root.as_ref(), Some(&next), &self.id_map);
        let mut outcome = result;
        if action == A11yAction::Focus && result != A11yResult::Rejected {
            let resolved_req = focus_request.map(|t| t.map(|x| self.id_map.resolve_live(x)));
            match resolve_a11y_focus_target(id, result, resolved_req, &next, &order) {
                Some(target) => {
                    focus_request = Some(target);
                    outcome = A11yResult::Handled;
                }
                None => outcome = A11yResult::Rejected,
            }
        }
        let change = Change {
            explicit: a11y_events,
            focus_request,
            ..Change::default()
        };
        let changed = self.apply_focus_and_publish(next, &order, change);
        self.sync_capture_state(false, prev_focus);
        self.flush_cursor_reset(&mut effects);
        if outcome != A11yResult::Unsupported || changed {
            push_redraw(&mut effects);
        }
        (outcome, effects)
    }

    pub(super) fn publish_a11y(&mut self, explicit: Vec<A11yEvent>) {
        let _ = self.publish(Change {
            explicit,
            ..Change::default()
        });
    }

    /// `publish` builds the next snapshot and publishes it when anything semantic changed,
    /// returning true when the published tree or the focus changed.
    pub(super) fn publish(&mut self, change: Change) -> bool {
        let next = self.build_raw_next();
        let order = collect_focus_order(self.root.as_ref(), Some(&next), &self.id_map);
        self.apply_focus_and_publish(next, &order, change)
    }

    fn build_raw_next(&mut self) -> A11ySnapshot {
        let revision = self.snapshot.revision.saturating_add(1);
        build_raw_snapshot(
            self.root.as_ref(),
            &mut self.id_map,
            &self.title,
            self.size,
            revision,
        )
    }

    fn apply_focus_and_publish(
        &mut self,
        mut next: A11ySnapshot,
        order: &[NodeId],
        change: Change,
    ) -> bool {
        let explicit = self.clean_explicit(change.explicit);
        let resolved_req = change
            .focus_request
            .map(|t| t.map(|id| self.id_map.resolve_live(id)));
        let moved = resolved_req.is_some_and(|target| self.focus.set(target, order));
        let focus_changed = self.focus.reconcile(order) || moved;
        apply_focus_to_snapshot(&mut next, self.focus.current());
        let diff = diff_snapshots(&self.snapshot, &next, explicit, change.ime_commit);
        if !diff.changed {
            return focus_changed;
        }
        for id in diff.destroyed {
            self.id_map.retire(id);
        }
        let mut pending = std::mem::take(&mut self.snapshot.events);
        pending.extend(diff.events);
        // A password shown as plain text and then hidden must not keep its typed text queued.
        scrub_text_events(&mut pending, &next);
        next.events = pending;
        self.snapshot = next;
        true
    }

    /// `clean_explicit` drops the events only the core may emit and maps each widget id onto the
    /// id its node carries.
    fn clean_explicit(&self, mut explicit: Vec<A11yEvent>) -> Vec<A11yEvent> {
        explicit.retain(|ev| !ev.core_derived());
        for ev in &mut explicit {
            ev.remap_ids(|id| self.id_map.resolve_live(id));
        }
        explicit
    }
}
