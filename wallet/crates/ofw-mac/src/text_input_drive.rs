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
    let _ = drive_ime_sync_focus(host);
    let snap = host.snapshot();
    // Each step's events enter their wiping batch inside `with_ime`, so a host that unwinds after
    // the closure ran still wipes them.
    let batch = host.with_ime(|ime| {
        let origin = ime.key_down_origin_or(snap.focus);
        let _ = ime.sync_snapshot(&snap);
        let events = ime.finish_key_down(key_event.0.take());
        if let Some(Event::Text(text)) = events.last() {
            ime.plain_widths.record_insert(&snap, None, text);
        }
        EventBatch::plain(origin, events)
    });
    drive_ime_batch(host, batch);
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
    // The guard wipes the flushed text if a host query below unwinds before dispatch.
    let mut pending =
        host.with_ime(|ime| WipeEvents(ime.take_pending_text().into_iter().collect()));
    let Some(ev) = pending.0.first_mut() else {
        return true;
    };
    let before = (host.focus_changes(), host.with_ime(|ime| ime.epoch));
    let had_marked = host.with_ime(|ime| ime.has_marked_text());
    if let Event::Text(text) = ev {
        let snap = host.snapshot();
        host.with_ime(|ime| ime.plain_widths.record_insert(&snap, None, text));
    }
    let _ = host.dispatch_mut(ev);
    drop(pending);
    let after_mark = (host.focus_changes(), host.with_ime(|ime| ime.epoch));
    let after = host.snapshot();
    let stale = after_mark != before
        || drive_ime_sync_focus(host)
        || after.focus != origin
        || is_secure_focus(&after)
        || host.with_ime(|ime| ime.is_key_down_aborted());
    if stale {
        abort_flushed_step(host, had_marked, before.1);
        return false;
    }
    true
}

fn abort_flushed_step(host: &mut impl ImeDriverHost, had_marked: bool, before_epoch: u64) {
    let discarded = host.with_ime(|ime| {
        let drop_old = (had_marked && ime.epoch == before_epoch)
            .then(|| ime.take_composition())
            .flatten();
        ime.abort_key_down();
        ime.mark_handled();
        drop_old
    });
    if let Some(d) = discarded {
        cancel_discarded(host, d);
    }
}

impl ImeState {
    pub(crate) fn reject_edit(&mut self) {
        self.advance_epoch();
        self.abort_key_down();
        self.mark_handled();
        self.clear_composition();
    }

    fn plain_preview(&self, text: &str) -> Option<WipeString> {
        let clean = crate::events::clean_typed_text;
        let Some(pending) = self.pending_insert.as_deref() else {
            return clean(text).map(WipeString::new);
        };
        let joined = WipeString::new([pending, text].concat());
        clean(&joined).map(WipeString::new)
    }
}

fn refused(
    host: &mut impl ImeDriverHost,
    snap: &ofw_ui::A11ySnapshot,
    text: &str,
    replacement: Utf16Range,
    marked: bool,
) -> bool {
    let (epoch, range, plain) = host.with_ime(|ime| {
        let range = ime.clamp_replacement(snap, replacement);
        let plain = !marked && range.is_none() && !ime.has_marked_text();
        (ime.epoch, range, plain.then(|| ime.plain_preview(text)))
    });
    let preview = match &plain {
        Some(Some(clean)) => clean.as_ref(),
        Some(None) => return false,
        None => text,
    };
    if !host.refuse_ime_edit(preview, range, marked) {
        return false;
    }
    // A native host may already have retired this press before re-entering AppKit.
    if host.with_ime(|ime| ime.epoch == epoch) {
        host.with_ime(ImeState::reject_edit);
        host.discard_input_context();
    }
    true
}

/// `drive_ime_insert_text` runs `insertText:replacementRange:` against `host`.
pub fn drive_ime_insert_text(host: &mut impl ImeDriverHost, text: String, replacement: Utf16Range) {
    let mut guarded = WipeString::new(text);
    let flush = host.with_ime(|ime| ime.should_flush_on_insert(replacement));
    let Some(origin) = prepare_ime_step(host, flush) else {
        return;
    };
    let snap = host.snapshot();
    if refused(host, &snap, &guarded, replacement, false) {
        return;
    }
    // The text leaves its guard only inside `with_ime`, so a host that unwinds first still wipes it.
    let batch = host.with_ime(|ime| {
        EventBatch::plain(origin, ime.insert_text(&snap, guarded.take(), replacement))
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
    if refused(host, &snap, &guarded, replacement, true) {
        return;
    }
    let batch = host.with_ime(|ime| {
        let events = ime.set_marked_text(&snap, guarded.take(), selected, replacement);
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
    host.with_ime(ImeState::clear_committing_owner);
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
    if host.with_ime(|ime| ime.has_marked_text()) {
        return;
    }
    let committed = events.0.iter().any(|ev| matches!(ev, Event::ImeCommit(_)));
    events.0.append(&mut cmd_guard.0);
    let batch_events = std::mem::take(&mut events.0);
    drive_ime_batch(host, EventBatch::new(snap.focus, batch_events));
    finish_post_dispatch(host);
    if committed && !host.with_ime(|ime| ime.has_marked_text()) {
        host.reconcile_secure_input();
        host.discard_input_context();
    }
}
