//! This module provides convenience wrappers that pair a [`TextInputHost`] with an [`ImeState`].

use ofw_ui::{A11ySnapshot, Event, Handled, NodeId};

use crate::text_input::{
    drive_ime_begin_key_down, drive_ime_discard, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_sync_focus,
    drive_ime_unmark_text, ImeDriverHost, ImeState, TextInputHost, Utf16Range,
};

struct PairHost<'a, H>(&'a mut H, &'a mut ImeState);

impl<H: TextInputHost> TextInputHost for PairHost<'_, H> {
    fn refuse_ime_edit(&mut self, text: &str, range: Option<(usize, usize)>, marked: bool) -> bool {
        self.0.refuse_ime_edit(text, range, marked)
    }

    fn ime_text(&self) -> Option<ofw_ui::ImeText> {
        self.0.ime_text()
    }

    fn snapshot(&self) -> A11ySnapshot {
        self.0.snapshot()
    }

    fn focus(&self) -> Option<NodeId> {
        self.0.focus()
    }

    fn focus_changes(&self) -> u64 {
        self.0.focus_changes()
    }

    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        self.0.dispatch_mut(ev)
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

#[cfg(test)]
mod tests {
    use super::PairHost;
    use crate::text_input::*;
    use crate::text_input_drive::document;
    use ofw_ui::{A11yAction, App, Event, Key, Mods, NodeId, TextField, Theme};

    fn pending() -> (App, ImeState) {
        let id = NodeId::next();
        let field = TextField::new().with_id(id).with_value("AB");
        let mut app = App::new(Box::new(field), Theme::light());
        assert!(app.set_focus(Some(id)).0);
        app.perform_a11y(id, A11yAction::SetCaret(0), None);
        let mut ime = ImeState::new();
        assert!(drive_begin_key_down(&mut app, &mut ime));
        drive_insert_text(&mut app, &mut ime, "😀".into(), Utf16Range::NOT_FOUND);
        (app, ime)
    }

    #[test]
    fn query_and_replacement_use_the_same_document() {
        let (mut app, mut ime) = pending();
        let doc = document(&mut PairHost(&mut app, &mut ime)).unwrap();
        let first = Utf16Range::new(0, 1);
        let (text, actual) = substring_from_snapshot(&*doc, first).unwrap();
        assert_eq!(text, "😀");
        assert_eq!(actual, Utf16Range::new(0, 2));
        assert_eq!(first_rect_from_snapshot(&*doc, first).1, actual);
        drive_insert_text(&mut app, &mut ime, "Z".into(), actual);
        drive_finish_key_down(&mut app, &mut ime, None);
        assert_eq!(app.ime_text().unwrap().info().value, "ZAB");
    }

    #[test]
    fn querying_a_pending_insert_delivers_it_only_once() {
        let (mut app, mut ime) = pending();
        for _ in 0..2 {
            let doc = document(&mut PairHost(&mut app, &mut ime)).unwrap();
            assert_eq!(selected_range_from_snapshot(&*doc), Utf16Range::new(2, 0));
        }
        let key = Event::Key {
            key: Key::Backspace,
            down: true,
            mods: Mods::NONE,
        };
        drive_finish_key_down(&mut app, &mut ime, Some(key));
        assert_eq!(app.ime_text().unwrap().info().value, "😀AB");
    }

    #[test]
    fn queries_keep_shortcuts_and_control_keys_out_of_the_text() {
        for (text, shortcut) in [("x", true), ("\r", false)] {
            let (mut app, mut ime) = pending();
            assert!(drive_begin_key_down(&mut app, &mut ime));
            ime.shortcut = shortcut;
            drive_insert_text(&mut app, &mut ime, text.into(), Utf16Range::NOT_FOUND);
            let doc = document(&mut PairHost(&mut app, &mut ime)).unwrap();
            assert_eq!(doc.text().unwrap().value, "AB");
            let key = Event::Key {
                key: Key::Right,
                down: true,
                mods: Mods::NONE,
            };
            drive_finish_key_down(&mut app, &mut ime, Some(key));
            let doc = app.ime_text().unwrap();
            assert_eq!(doc.info().value, "AB");
            assert_eq!(doc.info().caret, 1);
        }
    }
}
