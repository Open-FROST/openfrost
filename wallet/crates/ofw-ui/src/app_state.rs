//! This module holds the [`App`] calls that read its focus, identifiers, size and theme, and the
//! calls that move focus or replace and update the widget tree.

use super::publish::Change;
use super::App;
use crate::access::{A11yAction, A11yKey, A11yResult, A11ySnapshot, A11yValue, NodeId, NodeIdMap};
use crate::access_diff::DiffResult;
use crate::action_scope::{ActionMeta, ActionScopeGuard};
use crate::app_queues::push_redraw;
use crate::app_route::perform_along;
use crate::app_secure::{filter_clipboard_effects, scrub_text_events, SecureView, TaggedEffect};
use crate::event::{AppEffect, Cursor};
use crate::geometry::{Point, Size};
use crate::theme::Theme;
use crate::widget::Widget;

/// The first publish sets the baseline. Remember covered updates as well so
/// dismissing a dialog never replays background progress.
pub(super) struct LiveSpeech {
    last: std::collections::BTreeMap<NodeId, crate::Announcement>,
    // A recovery publish has no effect drain. Keep only the latest visible
    // change for each live region until the host can receive it.
    pending: std::collections::BTreeMap<NodeId, crate::Announcement>,
}

impl LiveSpeech {
    pub(super) fn new(records: &crate::access_record::Records) -> Self {
        Self {
            last: records.speech.clone(),
            pending: std::collections::BTreeMap::new(),
        }
    }
}

impl App {
    pub(super) fn collect_live_speech(
        &mut self,
        next: &A11ySnapshot,
        events: &mut Vec<crate::A11yEvent>,
    ) {
        let speech = &mut self.speech;
        speech.pending.retain(|id, message| {
            self.build.records.speech.get(id) == Some(message)
                && crate::app_a11y_gate::can_deliver_to(next, *id)
        });
        for (&id, message) in &self.build.records.speech {
            if speech.last.get(&id) != Some(message)
                && self.snapshot.node(id).is_some()
                && crate::app_a11y_gate::can_deliver_to(next, id)
            {
                let _ = speech.pending.insert(id, message.clone());
                events.push(crate::A11yEvent::Announcement(message.clone()));
            }
        }
        speech.last.clone_from(&self.build.records.speech);
    }

    /// `republish` lays out the widget tree and refreshes the published snapshot without draining
    /// widget effect queues, recovering consistent focus and node state after a caught panic.
    ///
    /// The panic may have dropped a cursor change before the host saw it, so `App` takes the
    /// default cursor as current and marks the host's cursor stale. The next effects always carry
    /// a `SetCursor`, even when the cursor did not change. It names the cursor a widget chose
    /// during that event, or else `Cursor::Default`.
    pub fn republish(&mut self) {
        self.drop_live_capture();
        self.pointer_capture = None;
        self.held_buttons.clear();
        self.cursor = Cursor::Default;
        self.pending_cursor_reset = true;
        self.host_cursor_stale = true;
        self.layout_tree();
        self.publish_a11y(Vec::new(), true);
    }

    /// `secure_view` records what the published snapshot says about secure input.
    pub(super) fn secure_view(&self) -> SecureView {
        SecureView {
            focus: self.snapshot.is_secure_focus(),
            widgets: self.build.secure_widgets.clone(),
        }
    }

    pub(super) fn filter_effects(
        &mut self,
        tagged: Vec<TaggedEffect>,
        before: &SecureView,
    ) -> Vec<AppEffect> {
        let after = (&self.secure_view(), &self.build.records);
        let mut effects = filter_clipboard_effects(tagged, &self.id_map, before, after);
        self.drain_live_speech(&mut effects);
        effects
    }

    fn drain_live_speech(&mut self, effects: &mut Vec<AppEffect>) {
        let pending = std::mem::take(&mut self.speech.pending);
        effects.extend(pending.into_values().map(AppEffect::Announce));
    }

    pub(super) fn count_secure_turn(&mut self, next: &A11ySnapshot) {
        if self.snapshot.is_secure_focus() != next.is_secure_focus() {
            self.focus.count_change();
        }
    }

    pub(super) fn commit_snapshot(&mut self, mut next: A11ySnapshot, diff: DiffResult) {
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

    /// `cancel_owner` finds the widget that should receive a composition cancel for `live`. Any
    /// uncollided owner in the current build wins. Under a lock, when a duplicate node id cleared
    /// ownership, it falls back to the pre-lock owner matched by slot path, concrete type and live
    /// widget ids.
    pub(super) fn cancel_owner(&self, live: NodeId) -> Option<usize> {
        if let Some(owner) = self.build.records.owner(live) {
            return Some(owner);
        }
        let clean = self
            .is_locked()
            .then_some(self.clean_records.as_ref())
            .flatten()?;
        let old = clean.owner_live(live, &self.id_map)?;
        self.build.records.match_from(clean, old, &self.id_map)
    }

    /// `is_locked` reports whether the published snapshot is locked. A build that gives one id to
    /// two nodes, or whose seal would take the root it publishes or a modal node, is ambiguous. So
    /// is a build that places a widget outside `children()`, or one child twice, or in which a
    /// widget that published a modal node leaves a child to the toolkit. So is a build after which
    /// two widgets in the tree have ids that resolve to one live id, or a focus stop names a node
    /// that neither its widget nor a widget below it published. The snapshot of an ambiguous build
    /// holds only a window root, every clipboard write drops, and no input reaches a widget. The
    /// next build that is not ambiguous ends the lock.
    pub fn is_locked(&self) -> bool {
        self.snapshot.locked
    }

    /// `focus` returns the currently focused [`NodeId`], if any.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus.current()
    }

    /// `focus_changes` counts focus changes. The count grows each time focus moves or clears, each
    /// time a published snapshot turns the focused node secure or plain, and each time the window
    /// locks or unlocks.
    pub fn focus_changes(&self) -> u64 {
        self.focus.changes()
    }

    /// `set_focus` moves focus to `target` when valid, returning whether focus changed together
    /// with its effects. A change also delivers pending live speech after recovery.
    #[must_use = "the platform applies any effects produced by the focus change"]
    pub fn set_focus(&mut self, target: Option<NodeId>) -> (bool, Vec<AppEffect>) {
        let prev_focus = self.focus.current();
        let resolved = target.map(|id| self.id_map.resolve_live(id));
        let order = self.build.focus_order(&self.snapshot);
        let changed = self.focus.set(resolved, &order);
        let mut effects = Vec::new();
        if changed {
            let _ = self.publish(Change {
                prev_focus: Some(prev_focus),
                ..Change::default()
            });
            self.drain_live_speech(&mut effects);
            self.flush_cursor_reset(&mut effects);
            push_redraw(&mut effects);
        }
        (changed, effects)
    }

    /// `release_destroyed_a11y` notifies the identifier map that the bridge released `ids`. A
    /// destroyed id stays reserved until this call, so the bridge acknowledges each `Destroyed`
    /// event, even one whose element it never created. A removed secure widget's id stops
    /// wiping late events here too.
    pub fn release_destroyed_a11y(&mut self, ids: &[NodeId]) {
        for &id in ids {
            self.forget_released_secure(id);
            self.id_map.release(id);
        }
        self.forget_unheld_secure();
    }

    /// `id_for_key` returns the persistent [`NodeId`] mapped to `key` in this application's map.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        self.id_map.id_for_key(key)
    }

    /// `id_map` returns a shared reference to the persistent [`NodeIdMap`].
    pub fn id_map(&self) -> &NodeIdMap {
        &self.id_map
    }

    /// `size` returns the current logical viewport size.
    pub fn size(&self) -> Size {
        self.size
    }

    /// `scale` returns the current display scale factor.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// `theme` returns the active [`Theme`].
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// `set_theme` replaces the active [`Theme`] and re-lays out the widget tree.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme.with_text_scale(theme.text_scale);
        self.layout_tree();
        self.publish_a11y(Vec::new(), true);
    }

    /// `root` returns a shared reference to the root widget.
    pub fn root(&self) -> &dyn Widget {
        self.root.as_ref()
    }

    /// `set_root` replaces the root widget, reserves identifiers, lays out and publishes a
    /// snapshot. It returns the effects the new tree queued, which the platform applies.
    #[must_use = "the platform applies the effects the new tree queued"]
    pub fn set_root(&mut self, root: Box<dyn Widget>) -> Vec<AppEffect> {
        self.root = root;
        self.clean_records = None;
        // The capturing widget left with the old tree, even if a new widget reuses its id.
        self.drop_live_capture();
        self.sync_tree(true)
    }

    pub(super) fn run_a11y_action(
        &mut self,
        id: NodeId,
        origin: Point,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult {
        let Some(record) = self.build.records.publisher(id) else {
            return A11yResult::Unsupported;
        };
        let target = self.build.action_target(id, &self.id_map);
        let path = self.build.records.path(record);
        let meta = ActionMeta {
            theme: self.theme,
            focused: self.focus.current(),
            capture: self.pointer_capture.filter(|c| c.live),
            record,
            origin,
        };
        let _guard = ActionScopeGuard::enter(&mut self.id_map, self.build.clone(), meta);
        perform_along(
            self.root.as_mut(),
            &self.build.records,
            &path,
            target,
            (action, value),
        )
    }

    /// `update_root` mutates the root widget with access to the identifier map, then lays out and
    /// publishes. It returns the effects the tree queued, which the platform applies.
    #[must_use = "the platform applies the effects the tree queued"]
    pub fn update_root(
        &mut self,
        f: impl FnOnce(&mut dyn Widget, &mut NodeIdMap),
    ) -> Vec<AppEffect> {
        f(self.root.as_mut(), &mut self.id_map);
        self.sync_tree(false)
    }
}
