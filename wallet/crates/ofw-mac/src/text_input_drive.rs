//! This module drives [`ImeState`] callbacks and keystroke boundaries against [`ImeDriverHost`].

use ofw_ui::{Event, NodeId};

use crate::effects::is_secure_focus;
use crate::menu::{is_edit_menu_command, menu_command_event};
use crate::text_input::{
    drive_ime_batch, DiscardedComposition, EventBatch, ImeDriverHost, ImeState, TextInputHost,
    Utf16Range,
};
use crate::wipe::{WipeEventGuard, WipeEvents, WipeOptEvent, WipeString};

fn cancel_discarded(host: &mut impl TextInputHost, discarded: DiscardedComposition) {
    if let Some(owner) = discarded.owner {
        host.cancel_composition(owner);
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

/// `drive_ime_begin_key_down` records the focused node and starts per-keystroke tracking. It
/// returns `true` only when the press may proceed to `interpretKeyEvents:`.
pub fn drive_ime_begin_key_down(host: &mut impl ImeDriverHost) -> bool {
    host.reconcile_secure_input();
    let _ = drive_ime_sync_focus(host);
    let snap = host.snapshot();
    let secure = is_secure_focus(&snap);
    host.with_ime(|ime| {
        ime.begin_key_down(snap.focus);
        if secure {
            ime.abort_key_down();
        }
    });
    !secure
}

/// `drive_ime_finish_key_down` flushes plain key and text events at the end of `keyDown:`.
pub fn drive_ime_finish_key_down(host: &mut impl ImeDriverHost, key_event: Option<Event>) {
    let mut key_event = WipeOptEvent(key_event);
    let snap = host.snapshot();
    // Each step's events enter their wiping batch inside `with_ime`, so a host that unwinds after
    // the closure ran still wipes them.
    let (batch, discarded) = host.with_ime(|ime| {
        let origin = ime.key_down_origin_or(snap.focus);
        let discarded = ime.sync_snapshot(&snap);
        let events = ime.finish_key_down(key_event.0.take());
        (EventBatch::plain(origin, events), discarded)
    });
    if let Some(old) = discarded {
        // Materializing a mark can leave a command for the same field.
        // Cancelling it may re-enter the host and start another press.
        let before = (host.focus_changes(), host.with_ime(|ime| ime.epoch));
        cancel_discarded(host, old);
        if before != (host.focus_changes(), host.with_ime(|ime| ime.epoch)) {
            return;
        }
    }
    drive_ime_batch(host, batch);
}

mod step;
use step::{prepare_ime_step, refused, replacement_range};

// Return an owned document so a native callback can re-enter after the state borrow ends.
pub(crate) fn document(
    host: &mut impl ImeDriverHost,
) -> Option<Box<dyn crate::text_input::ImeSource>> {
    if host.with_ime(|ime| ime.pending_insert.is_some()) {
        let snap = host.snapshot();
        if crate::text_input_query::focused_node(&snap)
            .is_some_and(|node| node.text.is_some() && !crate::text_input_query::cannot_edit(node))
        {
            prepare_ime_step(host, true)?;
        }
    }
    Some(match host.ime_text() {
        Some(field) => Box::new(field),
        None => Box::new(host.snapshot()),
    })
}

/// `drive_ime_insert_text` runs `insertText:replacementRange:` against `host`.
pub fn drive_ime_insert_text(host: &mut impl ImeDriverHost, text: String, replacement: Utf16Range) {
    let mut guarded = WipeString::new(text);
    let flush = host.with_ime(|ime| ime.should_flush_on_insert(replacement));
    if !flush
        && host.with_ime(|ime| ime.shortcut && !ime.handled_by_ime && !ime.had_marked_before_key)
    {
        return;
    }
    let Some(origin) = prepare_ime_step(host, flush) else {
        return;
    };
    if !host.with_ime(|ime| ime.admit_insert(replacement, guarded.len())) {
        return;
    }
    let snap = host.snapshot();
    let range = replacement_range(host, &snap, replacement);
    if refused(host, &guarded, range, false) {
        return;
    }
    // The text leaves its guard only inside `with_ime`, so a host that unwinds first still wipes it.
    let batch = host.with_ime(|ime| {
        EventBatch::plain(
            origin,
            ime.insert_at(&snap, guarded.take(), replacement, range),
        )
    });
    drive_ime_batch(host, batch);
    finish_post_dispatch(host);
}

/// `drive_ime_set_marked_text` runs `setMarkedText:selectedRange:replacementRange:` against `host`.
pub fn drive_ime_set_marked_text(
    host: &mut impl ImeDriverHost,
    text: String,
    selected: Utf16Range,
    replacement: Utf16Range,
) {
    let mut guarded = WipeString::new(text);
    let Some(origin) = prepare_ime_step(host, true) else {
        return;
    };
    let snap = host.snapshot();
    let range = replacement_range(host, &snap, replacement);
    if refused(host, &guarded, range, true) {
        return;
    }
    let batch = host.with_ime(|ime| {
        let events = ime.mark_at(&snap, guarded.take(), selected, range);
        EventBatch::plain(origin, events)
    });
    drive_ime_batch(host, batch);
    finish_preedit(host);
}

// A replacement can move focus even when the host skips per-event synchronization.
fn finish_preedit(host: &mut impl ImeDriverHost) {
    let _ = drive_ime_sync_focus(host);
    let after = host.snapshot();
    let cleared = host.with_ime(|ime| {
        ime.clear_committing_owner();
        ime.reconcile_post_preedit(&after)
    });
    if cleared {
        host.discard_input_context();
    }
}

/// `drive_ime_unmark_text` runs `unmarkText` against `host`.
pub fn drive_ime_unmark_text(host: &mut impl ImeDriverHost) {
    if !host.with_ime(|ime| ime.has_marked_text()) {
        return;
    }
    let Some(origin) = prepare_ime_step(host, true) else {
        return;
    };
    let snap = host.snapshot();
    let batch = host.with_ime(|ime| EventBatch::plain(origin, ime.unmark_text(&snap)));
    drive_ime_batch(host, batch);
    finish_post_dispatch(host);
}

/// `finish_post_dispatch` forgets the owner a commit kept for panic recovery once its events
/// were dispatched without a panic.
fn finish_post_dispatch(host: &mut impl ImeDriverHost) {
    let discarded = host.with_ime(|ime| {
        ime.clear_committing_owner();
        ime.pending_cancel.take()
    });
    if let Some(old) = discarded {
        cancel_discarded(host, old);
    }
}

/// `drive_ime_menu_bar_command` dispatches a menu bar command. An Edit command first commits marked
/// text, and the commit and the command go out as one batch.
pub fn drive_ime_menu_bar_command(
    host: &mut impl ImeDriverHost,
    command_id: u32,
    clipboard_text: Option<String>,
) {
    let mut command = menu_command_event(command_id, clipboard_text);
    if is_edit_menu_command(command_id) {
        drive_edit_command(host, command);
    } else if let Some(ref mut ev) = command {
        let guard = WipeEventGuard(ev);
        let _ = host.dispatch_mut(guard.0);
    }
}

fn drive_edit_command(host: &mut impl ImeDriverHost, command: Option<Event>) {
    let mut cmd_guard = WipeEvents(command.into_iter().collect());
    if drive_ime_sync_focus(host) {
        return;
    }
    let snap = host.snapshot();
    let mut events = host.with_ime(|ime| WipeEvents(ime.unmark_text(&snap)));
    if host.with_ime(|ime| ime.pending_cancel.is_some()) {
        drive_ime_discard(host);
        return;
    }
    if host.with_ime(|ime| ime.has_marked_text()) {
        return;
    }
    let committed = events
        .0
        .iter()
        .any(|ev| matches!(ev, Event::ImeCommit(_) | Event::ImeUnmark));
    events.0.append(&mut cmd_guard.0);
    let batch_events = std::mem::take(&mut events.0);
    drive_ime_batch(host, EventBatch::new(snap.focus, batch_events));
    finish_post_dispatch(host);
    if committed && !host.with_ime(|ime| ime.has_marked_text()) {
        host.reconcile_secure_input();
        host.discard_input_context();
    }
}
