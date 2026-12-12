//! This module provides convenience wrappers that pair a [`TextInputHost`] with an [`ImeState`].

use ofw_ui::{A11ySnapshot, Event, Handled, NodeId};

use crate::text_input::{
    drive_ime_begin_key_down, drive_ime_discard, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_sync_focus,
    drive_ime_unmark_text, ImeDriverHost, ImeState, TextInputHost, Utf16Range,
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

    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        self.0.dispatch_mut(ev)
    }

    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled {
        self.0.deliver_to(id, ev)
    }

    fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> Handled {
        self.0.deliver_to_mut(id, ev)
    }

    fn cancel_composition(&mut self, owner: NodeId) {
        self.0.cancel_composition(owner);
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

/// `drive_discard_composition` abandons any active composition and cancels its owner's preedit.
pub fn drive_discard_composition(host: &mut impl TextInputHost, ime: &mut ImeState) {
    drive_ime_discard(&mut PairHost(host, ime));
}

/// `drive_sync_focus` drops stale compositions when focus or role changes on `host`.
pub fn drive_sync_focus(host: &mut impl TextInputHost, ime: &mut ImeState) -> bool {
    drive_ime_sync_focus(&mut PairHost(host, ime))
}

/// `drive_begin_key_down` records the focused node and starts per-keystroke tracking.
pub fn drive_begin_key_down(host: &mut impl TextInputHost, ime: &mut ImeState) -> bool {
    drive_ime_begin_key_down(&mut PairHost(host, ime))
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
