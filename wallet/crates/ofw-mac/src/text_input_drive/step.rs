//! Keep pending text and the next edit on the same focus and press.
use super::*;

pub(super) fn prepare_ime_step(
    host: &mut impl ImeDriverHost,
    flush_pending: bool,
) -> Option<Option<NodeId>> {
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
    let mut pending = host.with_ime(|ime| WipeOptEvent(ime.take_pending_text()));
    let Some(ev) = pending.0.as_mut() else {
        return true;
    };
    // An accessibility edit can move the insertion point after the first
    // preview. Validate again after draining the buffer so it counts once.
    if matches!(&*ev, Event::Text(text) if refused(host, text, None, false)) {
        return false;
    }
    let before = (host.focus_changes(), host.with_ime(|ime| ime.epoch));
    // A real text event consumes this press before dispatch can re-enter.
    // A control-only insert above still leaves the raw key for the host.
    let had_marked = host.with_ime(|ime| {
        ime.mark_handled();
        ime.has_marked_text()
    });
    let _ = host.dispatch_mut(ev);
    drop(pending);
    check_after_flush(host, origin, before, had_marked)
}

fn check_after_flush(
    host: &mut impl ImeDriverHost,
    origin: Option<NodeId>,
    before: (u64, u64),
    had_marked: bool,
) -> bool {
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

pub(super) fn replacement_range(
    host: &impl TextInputHost,
    snap: &ofw_ui::A11ySnapshot,
    replacement: Utf16Range,
) -> Option<(usize, usize)> {
    if replacement.location == crate::text_input::NS_NOT_FOUND {
        return None;
    }
    let field = host.ime_text();
    let source = field
        .as_ref()
        .map_or(snap as &dyn crate::text_input::ImeSource, |t| t);
    crate::text_input_query::replacement_range(source, replacement)
}

pub(super) fn refused(
    host: &mut impl ImeDriverHost,
    text: &str,
    range: Option<(usize, usize)>,
    marked: bool,
) -> bool {
    let (epoch, plain) = host.with_ime(|ime| {
        let plain = !marked && range.is_none() && !ime.has_marked_text();
        (ime.epoch, plain.then(|| ime.plain_preview(text)))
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
