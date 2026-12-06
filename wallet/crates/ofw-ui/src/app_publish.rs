//! This module publishes accessibility snapshots for [`App`]: it builds the next tree, applies
//! focus, cleans the explicit events and diffs the result against the published snapshot.

use std::collections::BTreeSet;

use super::{App, DEFAULT_TITLE, INITIAL_REVISION};
use crate::access::{A11yAction, A11yEvent, A11yResult, A11ySnapshot, NodeId, NodeIdMap};
use crate::access_diff::{diff_snapshots, DiffResult};
use crate::app_a11y::build_raw_snapshot;
use crate::app_a11y_gate::{apply_focus_to_snapshot, resolve_a11y_focus_target};
use crate::app_queues::{
    drain_widget_queues, push_redraw, reserve_widget_ids, translate_menu_effects,
};
use crate::app_secure::{
    filter_clipboard_effects, is_secure_focus, scrub_text_events, SecureView, TaggedEffect,
};
use crate::event::{AppEffect, Event};
use crate::focus::{collect_focus_order, FocusManager};
use crate::geometry::{Point, Size};
use crate::render::Fonts;
use crate::theme::Theme;
use crate::viewport::DEFAULT_SCALE;
use crate::widget::{EventOutcome, LayoutCx, Widget};

/// `Change` carries what one event or update hands to the next published snapshot.
#[derive(Default)]
pub(super) struct Change {
    pub(super) explicit: Vec<A11yEvent>,
    pub(super) focus_request: Option<Option<NodeId>>,
    pub(super) ime_commit: bool,
    pub(super) started_capture: bool,
    pub(super) prev_focus: Option<Option<NodeId>>,
}

impl App {
    /// `finish_handle_event` drains the widget queues after an event and publishes the result. It
    /// returns the queued effects without any clipboard write from a secure context.
    pub(super) fn finish_handle_event(
        &mut self,
        ev: &Event,
        mut out: EventOutcome,
        prev_focus: Option<NodeId>,
    ) -> Vec<AppEffect> {
        let before = self.secure_view();
        let focus_request = self.drain_event_queues(&mut out);
        let prev_cursor = self.cursor;
        let widget_cursor = self.take_widget_cursor(&mut out.effects);
        let started_capture = matches!(out.pointer_capture, Some(Some(_)));
        self.apply_post_event(ev, &out);
        self.settle_capture();
        let changed = self.publish(Change {
            explicit: std::mem::take(&mut out.a11y_events),
            focus_request,
            ime_commit: matches!(ev, Event::ImeCommit(_)),
            started_capture,
            prev_focus: Some(prev_focus),
        });
        let mut effects = self.filter_effects(out.effects, &before);
        if changed {
            push_redraw(&mut effects);
        }
        self.resolve_event_cursor(ev, prev_cursor, widget_cursor, &mut effects);
        effects
    }

    /// `filter_effects` filters `tagged` against `before` and the snapshot just published.
    fn filter_effects(&self, tagged: Vec<TaggedEffect>, before: &SecureView) -> Vec<AppEffect> {
        filter_clipboard_effects(tagged, &self.id_map, before, &self.secure_view())
    }

    /// `drain_event_queues` moves the widget queues into `out` and returns the focus request,
    /// where a request from the event itself wins.
    fn drain_event_queues(&mut self, out: &mut EventOutcome) -> Option<Option<NodeId>> {
        let mut widget_focus = None;
        drain_widget_queues(
            self.root.as_mut(),
            &mut out.effects,
            &mut out.a11y_events,
            &mut widget_focus,
        );
        out.focus_request.or(widget_focus)
    }

    pub(super) fn sync_tree(&mut self) -> Vec<AppEffect> {
        let before = self.secure_view();
        let prev_focus = self.focus.current();
        reserve_widget_ids(self.root.as_ref(), &mut self.id_map);
        self.settle_capture();
        let (tagged, a11y_events, focus_request) = self.drain_root_queues();
        self.note_cursor_effects(&tagged);
        self.layout_tree();
        let _ = self.publish(Change {
            explicit: a11y_events,
            focus_request,
            prev_focus: Some(prev_focus),
            ..Change::default()
        });
        let mut effects = self.filter_effects(tagged, &before);
        self.flush_cursor_reset(&mut effects);
        push_redraw(&mut effects);
        effects
    }

    /// `layout_tree` lays out the tree and settles the capture, because a layout can drop the
    /// capturing widget, such as a panel that a narrow window hides.
    pub(super) fn layout_tree(&mut self) {
        let mut cx = LayoutCx::new(&self.theme, &self.fonts, self.scale);
        let _ = self.root.layout(&mut cx, self.size);
        self.settle_capture();
    }

    pub(super) fn finish_a11y_action(
        &mut self,
        id: NodeId,
        action: A11yAction,
        result: A11yResult,
        origin: Point,
    ) -> (A11yResult, Vec<AppEffect>) {
        let before = self.secure_view();
        let prev_focus = self.focus.current();
        let (tagged, explicit, mut focus_request) = self.drain_action_queues(origin);
        self.layout_tree();
        let next = self.build_raw_next();
        let order = collect_focus_order(self.root.as_ref(), Some(&next), &self.id_map);
        let outcome =
            self.resolve_a11y_focus(id, &action, result, &next, &order, &mut focus_request);
        let change = Change {
            explicit,
            focus_request,
            prev_focus: Some(prev_focus),
            ..Change::default()
        };
        let changed = self.apply_focus_and_publish(next, &order, change);
        let mut effects = self.filter_effects(tagged, &before);
        self.flush_cursor_reset(&mut effects);
        if outcome != A11yResult::Unsupported || changed {
            push_redraw(&mut effects);
        }
        (outcome, effects)
    }

    fn drain_action_queues(
        &mut self,
        origin: Point,
    ) -> (Vec<TaggedEffect>, Vec<A11yEvent>, Option<Option<NodeId>>) {
        let (mut effects, a11y_events, focus_request) = self.drain_root_queues();
        translate_menu_effects(&mut effects, origin);
        self.note_cursor_effects(&effects);
        (effects, a11y_events, focus_request)
    }

    fn drain_root_queues(&mut self) -> (Vec<TaggedEffect>, Vec<A11yEvent>, Option<Option<NodeId>>) {
        let mut effects = Vec::new();
        let mut a11y_events = Vec::new();
        let mut focus_request = None;
        drain_widget_queues(
            self.root.as_mut(),
            &mut effects,
            &mut a11y_events,
            &mut focus_request,
        );
        (effects, a11y_events, focus_request)
    }

    fn resolve_a11y_focus(
        &self,
        id: NodeId,
        action: &A11yAction,
        result: A11yResult,
        next: &A11ySnapshot,
        order: &[NodeId],
        focus_request: &mut Option<Option<NodeId>>,
    ) -> A11yResult {
        if *action != A11yAction::Focus || result == A11yResult::Rejected {
            return result;
        }
        let resolved_req = focus_request.map(|t| t.map(|x| self.id_map.resolve_live(x)));
        match resolve_a11y_focus_target(id, result, resolved_req, next, order) {
            Some(target) => {
                *focus_request = Some(target);
                A11yResult::Handled
            }
            None => A11yResult::Rejected,
        }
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

    /// `build_raw_next` builds the next snapshot and records the widgets that build found secure.
    fn build_raw_next(&mut self) -> A11ySnapshot {
        let revision = self.snapshot.revision.saturating_add(1);
        let (next, secure_widgets) = build_raw_snapshot(
            self.root.as_ref(),
            &mut self.id_map,
            &self.title,
            self.size,
            revision,
        );
        self.secure_widgets = secure_widgets;
        next
    }

    fn apply_focus_and_publish(
        &mut self,
        mut next: A11ySnapshot,
        order: &[NodeId],
        change: Change,
    ) -> bool {
        let prev_focus = change.prev_focus.unwrap_or_else(|| self.focus.current());
        let explicit = self.clean_explicit(change.explicit);
        let focus_changed = self.apply_focus_change(order, change.focus_request);
        apply_focus_to_snapshot(&mut next, self.focus.current());
        self.count_secure_turn(&next);
        let diff = diff_snapshots(&self.snapshot, &next, explicit, change.ime_commit);
        let tree_changed = diff.changed;
        if tree_changed {
            self.commit_snapshot(next, diff);
        }
        self.sync_capture_state(change.started_capture, prev_focus);
        tree_changed || focus_changed
    }

    fn apply_focus_change(&mut self, order: &[NodeId], request: Option<Option<NodeId>>) -> bool {
        let resolved = request.map(|t| t.map(|id| self.id_map.resolve_live(id)));
        let moved = resolved.is_some_and(|target| self.focus.set(target, order));
        self.focus.reconcile(order) || moved
    }

    fn commit_snapshot(&mut self, mut next: A11ySnapshot, diff: DiffResult) {
        for id in diff.destroyed {
            self.id_map.retire(id);
        }
        let mut pending = std::mem::take(&mut self.snapshot.events);
        pending.extend(diff.events);
        // A password shown as plain text and then hidden must not keep its typed text queued.
        scrub_text_events(&mut pending, &next);
        next.events = pending;
        self.snapshot = next;
    }

    /// `count_secure_turn` counts a focus change when `next` turns the focused node secure or
    /// plain. A platform stops routing a key press to the node at that turn.
    fn count_secure_turn(&mut self, next: &A11ySnapshot) {
        if is_secure_focus(&self.snapshot) != is_secure_focus(next) {
            self.focus.count_change();
        }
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

pub(super) fn initial_focus_and_snapshot(
    root: &mut dyn Widget,
    theme: &Theme,
    fonts: &Fonts,
    id_map: &mut NodeIdMap,
    size: Size,
) -> (FocusManager, A11ySnapshot, BTreeSet<NodeId>) {
    reserve_widget_ids(root, id_map);
    let mut layout_cx = LayoutCx::new(theme, fonts, DEFAULT_SCALE);
    let _ = root.layout(&mut layout_cx, size);
    let (mut snapshot, secure_widgets) =
        build_raw_snapshot(root, id_map, DEFAULT_TITLE, size, INITIAL_REVISION);
    let mut focus = FocusManager::new();
    let order = collect_focus_order(root, Some(&snapshot), id_map);
    let _ = focus.reconcile(&order);
    apply_focus_to_snapshot(&mut snapshot, focus.current());
    (focus, snapshot, secure_widgets)
}
