//! This module publishes accessibility snapshots for [`App`]: it builds the next tree, applies
//! focus, cleans the explicit events and diffs the result against the published snapshot.

#[path = "app_publish/actions.rs"]
mod actions;
#[path = "app_publish/scroll.rs"]
mod scroll;
use super::App;
use crate::access::{A11yAction, A11yEvent, A11yResult, A11ySnapshot, NodeId};
use crate::access_diff::diff_snapshots;
use crate::app_a11y::build_raw_snapshot;
use crate::app_a11y_gate::apply_focus_to_snapshot;
use crate::app_a11y_gate::resolve_a11y_focus_target;
use crate::app_focus::{Explicit, Intents, Queued, TabMove, Turn};
pub(super) use crate::app_queues::initial_focus_and_snapshot;
use crate::app_queues::{
    drain_focus_requests, drain_widget_queues, push_redraw, reserve_widget_ids,
    scroll_focused_dialog, sync_menu_layer_restore_focus, translate_menu_effects,
};
use crate::app_secure::{SecureView, TaggedEffect};
use crate::event::{AppEffect, Event, Key};
use crate::geometry::Point;
use crate::widget::{EventOutcome, LayoutCx};
use crate::widgets::dialog::Reveal;

#[derive(Default)]
pub(super) struct Change {
    pub(super) intents: Intents,
    explicit: Vec<A11yEvent>,
    ime_commit: bool,
    started_capture: bool,
    scroll_focus: bool,
    wheel: bool,
    scroll_target: Option<NodeId>,
}

impl Change {
    pub(super) fn focus(intents: Intents) -> Self {
        Self {
            intents,
            ..Self::default()
        }
    }
}

pub(super) struct Published {
    changed: bool,
    tab_handled: bool,
}

impl App {
    pub(super) fn finish_handle_event(
        &mut self,
        ev: &Event,
        mut out: EventOutcome,
    ) -> (Vec<AppEffect>, bool) {
        self.history.interrupted_tab = out.tab;
        let before = self.secure_view();
        let (prev_cursor, widget_cursor) = (self.cursor, self.take_widget_cursor(&mut out.effects));
        let change = self.prepare_event_change(ev, &mut out);
        let published = self.publish(change);
        let mut effects = self.filter_effects(out.effects, &before);
        if published.changed {
            push_redraw(&mut effects);
        }
        self.resolve_event_cursor(ev, prev_cursor, widget_cursor, &mut effects);
        (effects, published.tab_handled)
    }

    fn prepare_event_change(&mut self, ev: &Event, out: &mut EventOutcome) -> Change {
        let requests =
            drain_widget_queues(self.root.as_mut(), &mut out.effects, &mut out.a11y_events);
        let pre = self.authorize(requests);
        self.apply_post_event(ev, out);
        let intents = Intents {
            callbacks: std::mem::take(&mut out.callbacks),
            pre,
            tab: out.tab,
            post: drain_focus_requests(self.root.as_mut()),
            ..Intents::default()
        };
        self.settle_capture();
        Change {
            explicit: std::mem::take(&mut out.a11y_events),
            intents,
            ime_commit: matches!(ev, Event::ImeCommit(_) | Event::ImeUnmark) && !out.refused_edit,
            wheel: matches!(ev, Event::Scroll { .. }),
            started_capture: matches!(out.pointer_capture, Some(Some(_))),
            scroll_target: None,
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

    fn authorize(&self, requests: Vec<Queued>) -> Vec<Explicit> {
        requests
            .into_iter()
            .filter(|q| q.authorized(&self.build))
            .map(|q| q.intent)
            .collect()
    }

    pub(super) fn sync_tree(&mut self, scroll_focus: bool) -> Vec<AppEffect> {
        let before = self.secure_view();
        reserve_widget_ids(self.root.as_ref(), &mut self.id_map);
        let (tagged, mut change) = if super::screen::pending_refusal(self.root.as_ref()) {
            let (tagged, change, _) = self.prepare_a11y_layout(Point::ZERO, None);
            (tagged, change)
        } else {
            self.layout_tree();
            let (tagged, explicit, post) = crate::app_queues::drain_root(self.root.as_mut());
            self.note_cursor_effects(&tagged);
            let intents = Intents::after_layout(post);
            (
                tagged,
                Change {
                    explicit,
                    intents,
                    ..Change::default()
                },
            )
        };
        change.scroll_focus = scroll_focus;
        let _ = self.publish(change);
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

    pub(super) fn publish_a11y(&mut self, tab: Option<TabMove>, scroll_focus: bool) {
        let mut intents = Intents::after_layout(drain_focus_requests(self.root.as_mut()));
        intents.tab = tab;
        let _ = self.publish(Change {
            scroll_focus,
            ..Change::focus(intents)
        });
    }

    pub(super) fn publish(&mut self, change: Change) -> Published {
        let next = self.build_raw_next();
        let order = self.build.focus_order(&next);
        self.apply_focus_and_publish(next, order, change)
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
        mut order: Vec<NodeId>,
        mut change: Change,
    ) -> Published {
        let prev = self.focus.current();
        let queued = change.intents.tab.is_some();
        let turn = Turn::new(&next, &self.id_map, &self.build, &order);
        let intents = std::mem::take(&mut change.intents);
        let result = self
            .history
            .apply(self.root.as_mut(), &mut self.focus, &turn, intents);
        let moved =
            prev != self.focus.current() || change.scroll_focus || result.decision.modal_reset;
        let rebuilt = self.reveal_focus(&mut next, &mut order, &change, moved, prev);
        apply_focus_to_snapshot(&mut next, self.focus.current());
        self.commit_focus(next, &order, change, result, rebuilt, queued)
    }

    fn commit_focus(
        &mut self,
        next: A11ySnapshot,
        order: &[NodeId],
        change: Change,
        result: crate::app_focus::Resolution,
        rebuilt: bool,
        queued: bool,
    ) -> Published {
        let traversed = result.decision.traversed && self.snapshot.focus != next.focus;
        let turn = Turn::new(&next, &self.id_map, &self.build, order);
        let replaced = self
            .history
            .commit(self.root.as_mut(), &turn, result, rebuilt);
        let tab_handled =
            queued && (traversed || !next.locked && !self.history.prev_modals.is_empty());
        let changed = self.finish_snapshot(next, change, replaced);
        Published {
            changed,
            tab_handled,
        }
    }

    fn finish_snapshot(&mut self, next: A11ySnapshot, change: Change, replaced: bool) -> bool {
        let prev = self.snapshot.focus;
        let mut explicit = crate::app_queues::clean_explicit_events(change.explicit, &self.id_map);
        if prev != next.focus {
            self.root.root_focus_changed(next.focus);
        } else if replaced
            && next.focus.is_some()
            && next.is_secure_focus()
            && self.snapshot.is_secure_focus()
        {
            self.focus.count_change();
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
        tree_changed
    }
}
