//! This module drives [`ImeState`] callbacks and keystroke boundaries against [`ImeDriverHost`].

use ofw_ui::{A11ySnapshot, Event, Handled, NodeId};

use crate::effects::is_secure_focus;
use crate::menu::{is_edit_menu_command, menu_command_event};
use crate::text_input::{
    drive_ime_batch, DiscardedComposition, EventBatch, ImeDriverHost, ImeState, TextInputHost,
    Utf16Range,
};

struct PairHost<'a, H>(&'a mut H, &'a mut ImeState);

impl<H: TextInputHost> TextInputHost for PairHost<'_, H> {
    fn snapshot(&self) -> A11ySnapshot {
        self.0.snapshot()
    }

    fn focus(&self) -> Option<NodeId> {
        self.0.focus()
    }

    fn focus_changes(&self) -> u64 {
        self.0.focus_changes()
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

    fn reconcile_secure_input(&mut self) {
        self.0.reconcile_secure_input();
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
    host.reconcile_secure_input();
    host.discard_input_context();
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

/// `drive_ime_begin_key_down` records the focused node and starts per-keystroke tracking. A
/// composition that focus left behind first ends and cancels its owner's preedit, so the new key
/// press starts without marked text. A press pinned on a secure field ends aborted at once.
pub fn drive_ime_begin_key_down(host: &mut impl ImeDriverHost) {
    host.reconcile_secure_input();
    let _ = drive_ime_sync_focus(host);
    let snap = host.snapshot();
    host.with_ime(|ime| {
        ime.begin_key_down(snap.focus);
        if is_secure_focus(&snap) {
            ime.abort_key_down();
        }
    });
}

/// `drive_ime_finish_key_down` flushes plain key and text events at the end of `keyDown:`.
pub fn drive_ime_finish_key_down(host: &mut impl ImeDriverHost, key_event: Option<Event>) {
    let _ = drive_ime_sync_focus(host);
    let snap = host.snapshot();
    let (origin, events) = host.with_ime(|ime| {
        let origin = ime.key_down_origin_or(snap.focus);
        let _ = ime.sync_snapshot(&snap);
        (origin, ime.finish_key_down(key_event))
    });
    drive_ime_batch(host, EventBatch::plain(origin, events));
}

fn prepare_ime_step(host: &mut impl ImeDriverHost, flush_pending: bool) -> Option<Option<NodeId>> {
    if drive_ime_sync_focus(host) {
        host.with_ime(|ime| {
            ime.abort_key_down();
            ime.mark_handled();
        });
        return None;
    }
    let snap = host.snapshot();
    let origin = host.with_ime(|ime| ime.step_origin(&snap))?;
    if flush_pending && !flush_pending_step(host, origin) {
        return None;
    }
    Some(origin)
}

fn flush_pending_step(host: &mut impl ImeDriverHost, origin: Option<NodeId>) -> bool {
    if let Some(ev) = host.with_ime(ImeState::take_pending_text) {
        let _ = host.dispatch(ev);
    }
    let after = host.snapshot();
    if drive_ime_sync_focus(host)
        || after.focus != origin
        || is_secure_focus(&after)
        || host.with_ime(|ime| ime.is_key_down_aborted())
    {
        host.with_ime(|ime| {
            let _ = ime.clear_composition();
            ime.abort_key_down();
            ime.mark_handled();
        });
        return false;
    }
    true
}

/// `drive_ime_insert_text` runs `insertText:replacementRange:` against `host`.
pub fn drive_ime_insert_text(host: &mut impl ImeDriverHost, text: String, replacement: Utf16Range) {
    let flush = host.with_ime(|ime| ime.should_flush_on_insert(replacement));
    let Some(origin) = prepare_ime_step(host, flush) else {
        return;
    };
    let snap = host.snapshot();
    let events = host.with_ime(|ime| ime.insert_text(&snap, text, replacement));
    drive_ime_batch(host, EventBatch::plain(origin, events));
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
    drive_ime_batch(host, EventBatch::plain(origin, events));
}

/// `drive_ime_unmark_text` runs `unmarkText` against `host`.
pub fn drive_ime_unmark_text(host: &mut impl ImeDriverHost) {
    let Some(origin) = prepare_ime_step(host, true) else {
        return;
    };
    let snap = host.snapshot();
    let events = host.with_ime(|ime| ime.unmark_text(&snap));
    drive_ime_batch(host, EventBatch::plain(origin, events));
}

/// `drive_ime_menu_bar_command` dispatches a menu bar command. An Edit command first commits marked
/// text, and the commit and the command go out as one batch.
pub fn drive_ime_menu_bar_command(
    host: &mut impl ImeDriverHost,
    command_id: u32,
    clipboard_text: Option<String>,
) {
    let command = menu_command_event(command_id, clipboard_text);
    if is_edit_menu_command(command_id) {
        drive_edit_command(host, command);
    } else if let Some(ev) = command {
        let _ = host.dispatch(ev);
    }
}

/// `drive_edit_command` delivers the commit of any marked text and then `command` as one batch, so
/// a commit that changes the batch mark stops the command. A composition that focus left behind
/// ends the press instead. Marked text that stays after the commit step was refused, for example
/// during an aborted outer `keyDown:`, so the press delivers nothing. The native input context
/// drops its marked text only for the composition this press committed, and never while a newer
/// composition is active.
fn drive_edit_command(host: &mut impl ImeDriverHost, command: Option<Event>) {
    if drive_ime_sync_focus(host) {
        return;
    }
    let snap = host.snapshot();
    let mut events = host.with_ime(|ime| ime.unmark_text(&snap));
    if host.with_ime(|ime| ime.has_marked_text()) {
        return;
    }
    let committed = events.iter().any(|ev| matches!(ev, Event::ImeCommit(_)));
    events.extend(command);
    drive_ime_batch(host, EventBatch::new(snap.focus, events));
    if committed && !host.with_ime(|ime| ime.has_marked_text()) {
        host.reconcile_secure_input();
        host.discard_input_context();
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

/// `drive_begin_key_down` records the focused node and starts per-keystroke tracking.
pub fn drive_begin_key_down(host: &mut impl TextInputHost, ime: &mut ImeState) {
    drive_ime_begin_key_down(&mut PairHost(host, ime));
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
