//! This module batches events produced by one native callback and drives [`ImeState`] against a
//! [`TextInputHost`].

use ofw_ui::{A11ySnapshot, App, Event, Handled, NodeId};

use crate::menu::{is_edit_menu_command, menu_command_event};
use crate::text_input::{DiscardedComposition, ImeState, Utf16Range};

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
    /// `deliver_to` sends `ev` directly to `id` when eligible.
    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled;
    /// `discard_input_context` tells the native input context to abandon marked text.
    fn discard_input_context(&mut self) {}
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

struct PairHost<'a, H>(&'a mut H, &'a mut ImeState);

impl<H: TextInputHost> TextInputHost for PairHost<'_, H> {
    fn snapshot(&self) -> A11ySnapshot {
        self.0.snapshot()
    }
    fn focus(&self) -> Option<NodeId> {
        self.0.focus()
    }
    fn dispatch(&mut self, ev: Event) -> Handled {
        self.0.dispatch(ev)
    }
    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled {
        self.0.deliver_to(id, ev)
    }
    fn discard_input_context(&mut self) {
        self.0.discard_input_context();
    }
}

impl<H: TextInputHost> ImeDriverHost for PairHost<'_, H> {
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R {
        f(self.1)
    }
}

fn cancel_discarded(host: &mut impl TextInputHost, discarded: DiscardedComposition) {
    if let Some(id) = discarded.owner {
        let cancel = Event::ImePreedit {
            text: String::new(),
            caret: 0,
        };
        let _ = host.deliver_to(id, cancel);
    }
    host.discard_input_context();
}

/// `drive_batch` delivers `batch` through `host`, stopping if focus leaves `origin_focus`.
pub fn drive_batch(host: &mut impl TextInputHost, batch: EventBatch) {
    batch.deliver(host, |h| h.focus(), |h, ev| h.dispatch(ev));
}

/// `drive_ime_discard` abandons any active composition and cancels its owner's preedit.
pub fn drive_ime_discard(host: &mut impl ImeDriverHost) {
    if let Some(discarded) = host.with_ime(ImeState::take_composition) {
        cancel_discarded(host, discarded);
    }
}

/// `drive_ime_sync_focus` drops stale compositions when focus or role changes on `host`.
pub fn drive_ime_sync_focus(host: &mut impl ImeDriverHost) -> bool {
    let snap = host.snapshot();
    let Some(discarded) = host.with_ime(|ime| ime.sync_snapshot(&snap)) else {
        return false;
    };
    cancel_discarded(host, discarded);
    true
}

/// `drive_ime_finish_key_down` flushes plain key and text events at the end of `keyDown:`.
pub fn drive_ime_finish_key_down(host: &mut impl ImeDriverHost, key_event: Option<Event>) {
    let origin = host.focus();
    let events = host.with_ime(|ime| ime.finish_key_down(key_event));
    drive_batch(host, EventBatch::new(origin, events));
}

fn prepare_ime_step(host: &mut impl ImeDriverHost, flush_pending: bool) -> Option<Option<NodeId>> {
    if drive_ime_sync_focus(host) {
        host.with_ime(ImeState::mark_handled);
        return None;
    }
    let origin = host.focus();
    if flush_pending {
        if let Some(ev) = host.with_ime(ImeState::take_pending_text) {
            let _ = host.dispatch(ev);
        }
        if drive_ime_sync_focus(host) || host.focus() != origin {
            host.with_ime(|ime| {
                let _ = ime.clear_composition();
                ime.mark_handled();
            });
            return None;
        }
    }
    Some(origin)
}

/// `drive_ime_insert_text` runs `insertText:replacementRange:` against `host`.
pub fn drive_ime_insert_text(host: &mut impl ImeDriverHost, text: String, replacement: Utf16Range) {
    let flush = host.with_ime(|ime| ime.should_flush_on_insert(replacement));
    let Some(origin) = prepare_ime_step(host, flush) else {
        return;
    };
    let snap = host.snapshot();
    let events = host.with_ime(|ime| ime.insert_text(&snap, text, replacement));
    drive_batch(host, EventBatch::new(origin, events));
}

/// `drive_ime_set_marked_text` runs `setMarkedText:selectedRange:replacementRange:` against `host`.
pub fn drive_ime_set_marked_text(
    host: &mut impl ImeDriverHost,
    text: String,
    selected: Utf16Range,
    replacement: Utf16Range,
) {
    let Some(origin) = prepare_ime_step(host, true) else {
        return;
    };
    let snap = host.snapshot();
    let events = host.with_ime(|ime| ime.set_marked_text(&snap, text, selected, replacement));
    drive_batch(host, EventBatch::new(origin, events));
}

/// `drive_ime_unmark_text` runs `unmarkText` against `host`.
pub fn drive_ime_unmark_text(host: &mut impl ImeDriverHost) {
    let Some(origin) = prepare_ime_step(host, true) else {
        return;
    };
    let snap = host.snapshot();
    let events = host.with_ime(|ime| ime.unmark_text(&snap));
    drive_batch(host, EventBatch::new(origin, events));
}

/// `drive_ime_menu_bar_command` commits marked text for Edit commands and dispatches the command.
pub fn drive_ime_menu_bar_command(
    host: &mut impl ImeDriverHost,
    command_id: u32,
    clipboard_text: Option<String>,
) {
    let origin = host.focus();
    if is_edit_menu_command(command_id) {
        let had_marked = host.with_ime(|ime| ime.has_marked_text());
        drive_ime_unmark_text(host);
        if had_marked {
            host.discard_input_context();
        }
    }
    if let Some(ev) = menu_command_event(command_id, clipboard_text) {
        if host.focus() == origin {
            let _ = host.dispatch(ev);
        }
    }
}

/// `drive_discard_composition` abandons any active composition and cancels its owner's preedit.
pub fn drive_discard_composition(host: &mut impl TextInputHost, ime: &mut ImeState) {
    drive_ime_discard(&mut PairHost(host, ime));
}

/// `drive_sync_focus` drops stale compositions when focus or role changes on `host`.
pub fn drive_sync_focus(host: &mut impl TextInputHost, ime: &mut ImeState) -> bool {
    drive_ime_sync_focus(&mut PairHost(host, ime))
}

/// `drive_finish_key_down` flushes plain key and text events at the end of `keyDown:`.
pub fn drive_finish_key_down(
    host: &mut impl TextInputHost,
    ime: &mut ImeState,
    key_event: Option<Event>,
) {
    drive_ime_finish_key_down(&mut PairHost(host, ime), key_event);
}

/// `drive_insert_text` runs `insertText:replacementRange:` against `host` and `ime`.
pub fn drive_insert_text(
    host: &mut impl TextInputHost,
    ime: &mut ImeState,
    text: String,
    replacement: Utf16Range,
) {
    drive_ime_insert_text(&mut PairHost(host, ime), text, replacement);
}

/// `drive_set_marked_text` runs `setMarkedText:selectedRange:replacementRange:` against `host`.
pub fn drive_set_marked_text(
    host: &mut impl TextInputHost,
    ime: &mut ImeState,
    text: String,
    selected: Utf16Range,
    replacement: Utf16Range,
) {
    drive_ime_set_marked_text(&mut PairHost(host, ime), text, selected, replacement);
}

/// `drive_unmark_text` runs `unmarkText` against `host` and `ime`.
pub fn drive_unmark_text(host: &mut impl TextInputHost, ime: &mut ImeState) {
    drive_ime_unmark_text(&mut PairHost(host, ime));
}

/// `drive_menu_bar_command` commits marked text for Edit commands and dispatches the command.
pub fn drive_menu_bar_command(
    host: &mut impl TextInputHost,
    ime: &mut ImeState,
    command_id: u32,
    clipboard_text: Option<String>,
) {
    drive_ime_menu_bar_command(&mut PairHost(host, ime), command_id, clipboard_text);
}
