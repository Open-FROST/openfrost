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
    /// skipping `Text` after a handled `Key`.
    pub fn deliver<H>(
        self,
        host: &mut H,
        mut snapshot: impl FnMut(&H) -> A11ySnapshot,
        mut dispatch: impl FnMut(&mut H, Event) -> Handled,
    ) {
        if self.events.is_empty() {
            return;
        }
        let started_secure = self
            .origin_secure
            .unwrap_or_else(|| is_secure_focus(&snapshot(host)));
        let mut suppress_text = false;
        for ev in self.events {
            let snap = snapshot(host);
            if snap.focus != self.origin_focus || (!started_secure && is_secure_focus(&snap)) {
                break;
            }
            if suppress_text && matches!(ev, Event::Text(_)) {
                continue;
            }
            let is_key = matches!(ev, Event::Key { .. });
            if dispatch(host, ev).is_handled() && is_key {
                suppress_text = true;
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
    /// `dispatch` delivers one event and reports whether a widget handled the event.
    fn dispatch(&mut self, ev: Event) -> Handled;
    /// `deliver_to` sends `ev` directly to `id` when eligible.
    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled;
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

    fn dispatch(&mut self, ev: Event) -> Handled {
        self.handle_event(ev).0
    }

    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled {
        App::deliver_to(self, id, ev).0
    }
}

/// `ImeDriverHost` extends [`TextInputHost`] with scoped access to [`ImeState`] so native
/// callbacks hold no state borrow while dispatching events or calling AppKit.
pub trait ImeDriverHost: TextInputHost {
    /// `with_ime` mutates the host's [`ImeState`] without holding the borrow across dispatches.
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R;
}

/// `drive_batch` delivers `batch` through `host`, stopping if focus moves or turns secure.
pub fn drive_batch(host: &mut impl TextInputHost, batch: EventBatch) {
    batch.deliver(host, |h| h.snapshot(), |h, ev| h.dispatch(ev));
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
        let cancel = Event::ImePreedit {
            text: String::new(),
            caret: 0,
        };
        let (_, cancel_fx) = app.deliver_to(owner, cancel);
        effects.extend(cancel_fx);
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
        if self.in_key_down {
            self.key_down_aborted = true;
            self.handled_by_ime = true;
            self.pending_insert = None;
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
