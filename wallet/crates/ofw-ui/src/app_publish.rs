//! This module publishes accessibility snapshots for [`App`]: it builds the next tree, applies
//! focus, cleans the explicit events and diffs the result against the published snapshot.

use super::App;
use crate::access::{A11yAction, A11yEvent, A11yResult, A11ySnapshot, NodeId};
use crate::access_diff::diff_snapshots;
use crate::app_a11y::build_raw_snapshot;
use crate::app_a11y_gate::apply_focus_to_snapshot;
pub(super) use crate::app_queues::initial_focus_and_snapshot;
use crate::app_queues::{
    apply_focus_pair, drain_focus_requests, drain_widget_queues, push_redraw, reserve_widget_ids,
    scroll_focused_dialog, sync_menu_layer_restore_focus, translate_menu_effects,
};
use crate::app_secure::{SecureView, TaggedEffect};
use crate::event::{AppEffect, Event, Key};
use crate::geometry::Point;
use crate::widget::{EventOutcome, LayoutCx};
use crate::widgets::dialog::{resolve_dialog_initial_focus, Reveal};

struct A11yDrain {
    tagged: Vec<TaggedEffect>,
    explicit: Vec<A11yEvent>,
    req: Option<Option<NodeId>>,
    fb: Option<Option<NodeId>>,
}

/// `Change` carries what one event or update hands to the next published snapshot.
#[derive(Default)]
pub(super) struct Change {
    pub(super) explicit: Vec<A11yEvent>,
    pub(super) focus_request: Option<Option<NodeId>>,
    pub(super) fallback_focus: Option<Option<NodeId>>,
    pub(super) ime_commit: bool,
    pub(super) started_capture: bool,
    pub(super) prev_focus: Option<Option<NodeId>>,
    pub(super) scroll_focus: bool,
    pub(super) wheel: bool,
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
        let (prev_cursor, widget_cursor) = (self.cursor, self.take_widget_cursor(&mut out.effects));
        let change = self.prepare_event_change(ev, &mut out, prev_focus);
        let changed = self.publish(change);
        let mut effects = self.filter_effects(out.effects, &before);
        if changed {
            push_redraw(&mut effects);
        }
        self.resolve_event_cursor(ev, prev_cursor, widget_cursor, &mut effects);
        effects
    }

    fn prepare_event_change(
        &mut self,
        ev: &Event,
        out: &mut EventOutcome,
        prev_focus: Option<NodeId>,
    ) -> Change {
        let focus_request = self.drain_event_queues(out);
        let started_capture = matches!(out.pointer_capture, Some(Some(_)));
        self.apply_post_event(ev, out);
        let fallback_focus = drain_focus_requests(self.root.as_mut());
        self.settle_capture();
        Change {
            explicit: std::mem::take(&mut out.a11y_events),
            focus_request,
            fallback_focus,
            ime_commit: matches!(ev, Event::ImeCommit(_)),
            wheel: matches!(ev, Event::Scroll { .. }),
            started_capture,
            prev_focus: Some(prev_focus),
            scroll_focus: matches!(
                ev,
                Event::Key {
                    key: Key::Tab,
                    down: true,
                    ..
                }
            ),
        }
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

    pub(super) fn sync_tree(&mut self, scroll_focus: bool) -> Vec<AppEffect> {
        let before = self.secure_view();
        let prev_focus = self.focus.current();
        reserve_widget_ids(self.root.as_ref(), &mut self.id_map);
        self.layout_tree();
        let (tagged, a11y_events, focus_request) =
            crate::app_queues::drain_root(self.root.as_mut());
        self.note_cursor_effects(&tagged);
        let _ = self.publish(Change {
            explicit: a11y_events,
            focus_request,
            prev_focus: Some(prev_focus),
            scroll_focus,
            ..Change::default()
        });
        let mut effects = self.filter_effects(tagged, &before);
        self.flush_cursor_reset(&mut effects);
        push_redraw(&mut effects);
        effects
    }

    /// `layout_tree` lays out the tree and settles the capture, because a layout can drop the
    /// capturing widget, such as a panel that a narrow window hides. A menu layer that opened
    /// since the last layout first records the focus stop it returns to, whatever path lays out.
    pub(super) fn layout_tree(&mut self) {
        let focus = self.focus.current();
        sync_menu_layer_restore_focus(self.root.as_mut(), focus, &self.build, &self.id_map);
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
        let (before, prev) = (self.secure_view(), self.focus.current());
        let mut d = self.prepare_a11y_layout(origin);
        let next = self.build_raw_next();
        let order = self.build.focus_order(&next);
        let outcome = crate::app_queues::resolve_focus_action(
            id,
            &action,
            result,
            &next,
            &order,
            &self.id_map,
            &mut d.req,
        );
        let ch = a11y_change(d.explicit, d.req, d.fb, prev, action == A11yAction::Focus);
        let changed = self.apply_focus_and_publish(next, &order, ch);
        self.finish_a11y_effects(d.tagged, &before, outcome, changed)
    }

    fn prepare_a11y_layout(&mut self, origin: Point) -> A11yDrain {
        let (mut tagged, explicit, req) = crate::app_queues::drain_root(self.root.as_mut());
        translate_menu_effects(&mut tagged, origin);
        self.note_cursor_effects(&tagged);
        self.layout_tree();
        A11yDrain {
            tagged,
            explicit,
            req,
            fb: drain_focus_requests(self.root.as_mut()),
        }
    }

    fn finish_a11y_effects(
        &mut self,
        tagged: Vec<TaggedEffect>,
        before: &SecureView,
        outcome: A11yResult,
        changed: bool,
    ) -> (A11yResult, Vec<AppEffect>) {
        let mut effects = self.filter_effects(tagged, before);
        self.flush_cursor_reset(&mut effects);
        if outcome != A11yResult::Unsupported || changed {
            push_redraw(&mut effects);
        }
        (outcome, effects)
    }

    pub(super) fn publish_a11y(&mut self, explicit: Vec<A11yEvent>, scroll_focus: bool) {
        let focus_request = drain_focus_requests(self.root.as_mut());
        let _ = self.publish(Change {
            explicit,
            focus_request,
            scroll_focus,
            ..Change::default()
        });
    }

    /// `publish` builds the next snapshot and publishes it when anything semantic changed,
    /// returning true when the published tree or the focus changed.
    pub(super) fn publish(&mut self, change: Change) -> bool {
        let next = self.build_raw_next();
        let order = self.build.focus_order(&next);
        self.apply_focus_and_publish(next, &order, change)
    }

    /// `build_raw_next` builds the next snapshot and records the widgets that build found secure.
    fn build_raw_next(&mut self) -> A11ySnapshot {
        let revision = self.snapshot.revision.saturating_add(1);
        reserve_widget_ids(self.root.as_ref(), &mut self.id_map);
        let (next, build) = build_raw_snapshot(
            self.root.as_ref(),
            &mut self.id_map,
            &self.title,
            self.size,
            revision,
        );
        if !next.locked {
            self.clean_records = Some(build.records.clone());
        }
        self.retire_secure(&build.secure_widgets);
        self.build = build;
        next
    }

    fn apply_focus_and_publish(
        &mut self,
        mut next: A11ySnapshot,
        order: &[NodeId],
        change: Change,
    ) -> bool {
        let prev = change.prev_focus.unwrap_or_else(|| self.focus.current());
        let mut explicit = crate::app_queues::clean_explicit_events(change.explicit, &self.id_map);
        let (focus_changed, dlg_reset) =
            self.apply_focus_step(&next, order, change.focus_request, change.fallback_focus);
        let moved =
            focus_changed || prev != self.focus.current() || change.scroll_focus || dlg_reset;
        if !self.keeps_live_capture(change.started_capture, prev) {
            next = self.maybe_scroll_dialog(next, Reveal::for_publish(moved, change.wheel));
        }
        apply_focus_to_snapshot(&mut next, self.focus.current());
        if prev != self.focus.current() {
            self.root.root_focus_changed(self.focus.current());
        }
        self.count_secure_turn(&next);
        self.collect_live_speech(&next, &mut explicit);
        let diff = diff_snapshots(&self.snapshot, &next, explicit, change.ime_commit);
        let tree_changed = diff.changed;
        if tree_changed {
            self.commit_snapshot(next, diff);
        }
        self.sync_capture_state(change.started_capture, prev);
        self.forget_unheld_secure();
        tree_changed || focus_changed
    }

    /// `maybe_scroll_dialog` keeps the focus target of each dialog in view, as `reveal` decides,
    /// and rebuilds when a dialog scrolled.
    fn maybe_scroll_dialog(&mut self, next: A11ySnapshot, reveal: Reveal) -> A11ySnapshot {
        let focused = self.focus.current();
        if scroll_focused_dialog(self.root.as_mut(), &next, &self.id_map, focused, reveal) {
            self.layout_tree();
            return self.build_raw_next();
        }
        next
    }

    fn apply_focus_step(
        &mut self,
        next: &A11ySnapshot,
        order: &[NodeId],
        primary: Option<Option<NodeId>>,
        fallback_in: Option<Option<NodeId>>,
    ) -> (bool, bool) {
        let (dlg_focus, dlg_reset) =
            resolve_dialog_initial_focus(self.root.as_mut(), next, &self.id_map, order);
        let fb = fallback_in
            .filter(|r| r.is_none_or(|id| order.contains(&self.id_map.resolve_live(id))))
            .or(dlg_focus);
        let changed = apply_focus_pair(&mut self.focus, &self.id_map, order, primary, fb);
        (changed, dlg_reset)
    }
}

fn a11y_change(
    explicit: Vec<A11yEvent>,
    focus_request: Option<Option<NodeId>>,
    fallback_focus: Option<Option<NodeId>>,
    prev: Option<NodeId>,
    scroll_focus: bool,
) -> Change {
    Change {
        explicit,
        focus_request,
        fallback_focus,
        prev_focus: Some(prev),
        scroll_focus,
        ..Change::default()
    }
}
