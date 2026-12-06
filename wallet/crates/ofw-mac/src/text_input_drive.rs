//! This module batches events produced by one native callback and drives [`ImeState`] against a
//! [`TextInputHost`].

use ofw_ui::{A11ySnapshot, App, Event, Handled, NodeId};

use crate::text_input::{ImeState, Utf16Range};

/// `EventBatch` pairs events built from one callback with the node focused when the batch started.
#[derive(Clone, Debug, PartialEq)]
pub struct EventBatch {
    /// This field records the focused node when the batch was built.
    pub origin_focus: Option<NodeId>,
    /// This list holds the ordered events produced by the callback.
    pub events: Vec<Event>,
}

impl EventBatch {
    /// `new` builds a batch tied to `origin_focus`.
    pub fn new(origin_focus: Option<NodeId>, events: Vec<Event>) -> EventBatch {
        EventBatch {
            origin_focus,
            events,
        }
    }

    /// `deliver` dispatches each event while focus stays on `origin_focus`, skipping `Text` after
    /// a handled `Key`.
    pub fn deliver<H>(
        self,
        host: &mut H,
        mut current_focus: impl FnMut(&H) -> Option<NodeId>,
        mut dispatch: impl FnMut(&mut H, Event) -> Handled,
    ) {
        let mut suppress_text = false;
        for ev in self.events {
            if current_focus(host) != self.origin_focus {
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
}

/// `drive_batch` delivers `batch` through `host`, stopping if focus leaves `origin_focus`.
pub fn drive_batch(host: &mut impl TextInputHost, batch: EventBatch) {
    batch.deliver(host, |h| h.focus(), |h, ev| h.dispatch(ev));
}

/// `drive_finish_key_down` flushes plain key and text events at the end of `keyDown:`.
pub fn drive_finish_key_down(
    host: &mut impl TextInputHost,
    ime: &mut ImeState,
    key_event: Option<Event>,
) {
    let batch = EventBatch::new(host.focus(), ime.finish_key_down(key_event));
    drive_batch(host, batch);
}

/// `drive_insert_text` runs `insertText:replacementRange:` against `host` and `ime`.
pub fn drive_insert_text(
    host: &mut impl TextInputHost,
    ime: &mut ImeState,
    text: String,
    replacement: Utf16Range,
) {
    let snap = host.snapshot();
    let batch = EventBatch::new(snap.focus, ime.insert_text(&snap, text, replacement));
    drive_batch(host, batch);
}

/// `drive_set_marked_text` runs `setMarkedText:selectedRange:replacementRange:` against `host`.
pub fn drive_set_marked_text(
    host: &mut impl TextInputHost,
    ime: &mut ImeState,
    text: String,
    selected: Utf16Range,
    replacement: Utf16Range,
) {
    let snap = host.snapshot();
    let batch = EventBatch::new(
        snap.focus,
        ime.set_marked_text(&snap, text, selected, replacement),
    );
    drive_batch(host, batch);
}

/// `drive_unmark_text` runs `unmarkText` against `host` and `ime`.
pub fn drive_unmark_text(host: &mut impl TextInputHost, ime: &mut ImeState) {
    let snap = host.snapshot();
    let batch = EventBatch::new(snap.focus, ime.unmark_text(&snap));
    drive_batch(host, batch);
}
