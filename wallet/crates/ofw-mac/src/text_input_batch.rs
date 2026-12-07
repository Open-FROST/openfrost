//! This module holds [`EventBatch`], [`TextInputHost`], [`ImeDriverHost`] and focus sync helpers.

use ofw_ui::{A11ySnapshot, App, AppEffect, Event, Handled, NodeId};

use crate::effects::is_secure_focus;
use crate::events::clean_typed_text;
use crate::secure::SecureInputState;
use crate::text_input::{ImeState, Utf16Range, NS_NOT_FOUND};

/// `EventBatch` pairs events built from one callback with the node focused when the batch started.
#[derive(Clone, Debug, PartialEq)]
pub struct EventBatch {
    /// This field records the focused node when the batch was built.
    pub origin_focus: Option<NodeId>,
    /// This list holds the ordered events produced by the callback.
    pub events: Vec<Event>,
    origin_secure: Option<bool>,
}

impl EventBatch {
    /// `new` builds a batch tied to `origin_focus`.
    pub fn new(origin_focus: Option<NodeId>, events: Vec<Event>) -> EventBatch {
        EventBatch {
            origin_focus,
            events,
            origin_secure: None,
        }
    }

    pub(crate) fn plain(origin_focus: Option<NodeId>, events: Vec<Event>) -> EventBatch {
        EventBatch {
            origin_focus,
            events,
            origin_secure: Some(false),
        }
    }

    /// `deliver` dispatches each event while focus stays on `origin_focus` without turning secure,
    /// skipping `Text` after a handled `Key`. The batch stops after any dispatch that changes
    /// `mark`, even when focus comes back to `origin_focus` within that dispatch.
    pub fn deliver<H: TextInputHost, M: PartialEq>(
        self,
        host: &mut H,
        mut mark: impl FnMut(&mut H) -> M,
    ) {
        if self.events.is_empty() {
            return;
        }
        let started_secure = self
            .origin_secure
            .unwrap_or_else(|| is_secure_focus(&host.snapshot()));
        let mut suppress_text = false;
        for ev in self.events {
            let snap = host.snapshot();
            if snap.focus != self.origin_focus || (!started_secure && is_secure_focus(&snap)) {
                break;
            }
            if suppress_text && matches!(ev, Event::Text(_)) {
                continue;
            }
            let is_key = matches!(ev, Event::Key { .. });
            let before = mark(host);
            suppress_text |= host.dispatch(ev).is_handled() && is_key;
            if mark(host) != before {
                break;
            }
        }
    }
}

/// `TextInputHost` connects platform-free IME and key batching to [`App`] or native `AppState`.
pub trait TextInputHost {
    /// `snapshot` returns the latest published accessibility snapshot.
    fn snapshot(&self) -> A11ySnapshot;
    /// `focus` returns the currently focused node identifier.
    fn focus(&self) -> Option<NodeId>;
    /// `focus_changes` returns [`App::focus_changes`] for the host's `App`.
    fn focus_changes(&self) -> u64;
    /// `dispatch` delivers one event and reports whether a widget handled the event.
    fn dispatch(&mut self, ev: Event) -> Handled;
    /// `deliver_to` sends `ev` directly to `id` when eligible.
    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled;
    /// `cancel_composition` sends the cancel of a discarded composition to `owner` through
    /// [`App::cancel_composition`], even behind a modal or while the window is locked.
    fn cancel_composition(&mut self, owner: NodeId);
    /// `discard_input_context` tells the native input context to abandon marked text.
    fn discard_input_context(&mut self) {}
    /// `reconcile_secure_input` syncs Carbon secure event input before AppKit re-entry.
    fn reconcile_secure_input(&mut self) {}
}

impl TextInputHost for App {
    fn snapshot(&self) -> A11ySnapshot {
        self.a11y_snapshot()
    }

    fn focus(&self) -> Option<NodeId> {
        self.focus()
    }

    fn focus_changes(&self) -> u64 {
        App::focus_changes(self)
    }

    fn dispatch(&mut self, ev: Event) -> Handled {
        self.handle_event(ev).0
    }

    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled {
        App::deliver_to(self, id, ev).0
    }

    fn cancel_composition(&mut self, owner: NodeId) {
        let _ = App::cancel_composition(self, owner);
    }
}

/// `ImeDriverHost` extends [`TextInputHost`] with scoped access to [`ImeState`] so native
/// callbacks hold no state borrow while dispatching events or calling AppKit.
pub trait ImeDriverHost: TextInputHost {
    /// `with_ime` mutates the host's [`ImeState`] without holding the borrow across dispatches.
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R;
}

/// `drive_batch` delivers `batch` through `host`. The batch stops once focus has left its origin
/// or turned secure.
pub fn drive_batch(host: &mut impl TextInputHost, batch: EventBatch) {
    batch.deliver(host, |h| h.focus_changes());
}

/// `drive_ime_batch` delivers `batch` through `host`. The batch also stops after a dispatch that
/// aborts the key press, discards a composition or runs a nested key press.
pub fn drive_ime_batch(host: &mut impl ImeDriverHost, batch: EventBatch) {
    batch.deliver(host, |h| (h.focus_changes(), h.with_ime(|ime| ime.epoch)));
}

/// `sync_focus_state` syncs `ime` and `secure_input` to `app`'s snapshot and cancels any abandoned
/// composition owner, reporting whether a composition was discarded.
pub fn sync_focus_state(
    app: &mut App,
    ime: &mut ImeState,
    secure_input: &mut SecureInputState,
    effects: &mut Vec<AppEffect>,
) -> bool {
    let mut snap = app.a11y_snapshot();
    let discarded = ime.sync_snapshot(&snap);
    if let Some(owner) = discarded.and_then(|d| d.owner) {
        effects.extend(app.cancel_composition(owner));
        snap = app.a11y_snapshot();
    }
    secure_input.set_secure_focus(is_secure_focus(&snap));
    discarded.is_some()
}

impl ImeState {
    pub(crate) fn mark_handled(&mut self) {
        self.handled_by_ime = true;
    }

    pub(crate) fn abort_key_down(&mut self) {
        if !self.in_key_down {
            return;
        }
        if !self.key_down_aborted {
            self.advance_epoch();
        }
        self.key_down_aborted = true;
        self.handled_by_ime = true;
        self.pending_insert = None;
    }

    /// `advance_epoch` marks a change that ends every event batch in flight. A key press abort, a
    /// nested key press and panic recovery each advance the epoch. Every commit, replacement or
    /// discard of marked text does too. A batch reads the epoch after its own `ImeState` step,
    /// so that step never stops it.
    pub(crate) fn advance_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// `clear_after_panic` drops the composition after a caught panic and always advances the
    /// epoch, so every event batch in flight stops. A `keyDown:` in progress keeps its origin and
    /// turns aborted, so its later callbacks and its finish deliver nothing. Outside a `keyDown:`,
    /// key-down tracking resets.
    pub fn clear_after_panic(&mut self) {
        self.advance_epoch();
        let _ = self.clear_composition();
        if self.in_key_down {
            self.abort_key_down();
        } else {
            self.reset_key_down();
        }
    }

    pub(crate) fn is_key_down_aborted(&self) -> bool {
        self.key_down_aborted
    }

    pub(crate) fn key_down_origin_or(&self, fallback: Option<NodeId>) -> Option<NodeId> {
        if self.in_key_down {
            self.key_down_origin
        } else {
            fallback
        }
    }

    pub(crate) fn step_origin(&mut self, snapshot: &A11ySnapshot) -> Option<Option<NodeId>> {
        if is_secure_focus(snapshot) {
            self.abort_key_down();
            self.handled_by_ime = true;
            return None;
        }
        if self.in_key_down {
            if self.key_down_aborted || snapshot.focus != self.key_down_origin {
                self.abort_key_down();
                return None;
            }
            Some(self.key_down_origin)
        } else {
            Some(snapshot.focus)
        }
    }

    pub(crate) fn blocks_callback(&mut self, snapshot: &A11ySnapshot) -> bool {
        let discarded = self.sync_snapshot(snapshot).is_some();
        let secure = is_secure_focus(snapshot);
        let aborted =
            self.in_key_down && (self.key_down_aborted || snapshot.focus != self.key_down_origin);
        if discarded || secure || aborted {
            self.abort_key_down();
            self.handled_by_ime = true;
            return true;
        }
        false
    }

    pub(crate) fn should_flush_on_insert(&self, replacement: Utf16Range) -> bool {
        replacement.location != NS_NOT_FOUND || self.marked.is_some()
    }

    pub(crate) fn take_pending_text(&mut self) -> Option<Event> {
        let pending = self.pending_insert.take()?;
        clean_typed_text(&pending).map(Event::Text)
    }
}

pub(crate) fn plain_key_events(key_event: Option<Event>, inserted: Option<String>) -> Vec<Event> {
    let shortcut = matches!(
        key_event,
        Some(Event::Key { mods, .. }) if mods.cmd || mods.ctrl
    );
    let mut events = Vec::new();
    if let Some(ev) = key_event {
        events.push(ev);
    }
    if !shortcut {
        if let Some(text) = inserted.as_deref().and_then(clean_typed_text) {
            events.push(Event::Text(text));
        }
    }
    events
}
