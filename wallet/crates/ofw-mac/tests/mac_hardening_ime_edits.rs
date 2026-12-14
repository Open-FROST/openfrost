//! Regression tests proving, against a host that syncs after every event as the native host does,
//! that a composition without a focused owner or in a full field does not linger, and that a
//! finished commit forgets the owner kept for panic recovery.

use ofw_mac::text_input::{
    drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_set_marked_text, drive_ime_unmark_text, ImeDriverHost, ImeState, TextInputHost,
    Utf16Range,
};
use ofw_ui::{
    A11ySnapshot, App, Column, Event, Handled, Key, Mods, NodeId, Size, TextField, Theme,
};

/// `SyncingHost` syncs [`ImeState`] after every dispatched event, as the native host does through
/// its per-step focus sync.
struct SyncingHost {
    app: App,
    ime: ImeState,
}

impl TextInputHost for SyncingHost {
    fn snapshot(&self) -> A11ySnapshot {
        self.app.a11y_snapshot()
    }
    fn focus(&self) -> Option<NodeId> {
        self.app.focus()
    }
    fn focus_changes(&self) -> u64 {
        self.app.focus_changes()
    }
    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        let handled = self.app.handle_event_mut(ev).0;
        let _ = self.ime.sync_snapshot(&self.app.a11y_snapshot());
        handled
    }
    fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> Handled {
        TextInputHost::deliver_to_mut(&mut self.app, id, ev)
    }
    fn cancel_composition(&mut self, owner: NodeId) {
        TextInputHost::cancel_composition(&mut self.app, owner);
    }
}

impl ImeDriverHost for SyncingHost {
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R {
        f(&mut self.ime)
    }
}

fn host_with_field(max_chars: Option<usize>) -> SyncingHost {
    let id = NodeId::next();
    let field = TextField::new().with_id(id);
    let field = match max_chars {
        Some(max) => field.max_chars(max),
        None => field,
    };
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    app.resize(Size::new(300.0, 100.0), 1.0);
    assert!(app.set_focus(Some(id)).0);
    SyncingHost {
        app,
        ime: ImeState::new(),
    }
}

/// `type_key` types `text` through one buffered `keyDown:` whose key event reaches the field first.
fn type_key(host: &mut SyncingHost, text: &str) {
    let key = Event::Key {
        key: Key::Char('a'),
        mods: Mods::NONE,
        down: true,
    };
    let _ = drive_ime_begin_key_down(host);
    drive_ime_insert_text(host, text.into(), Utf16Range::NOT_FOUND);
    drive_ime_finish_key_down(host, Some(key));
    let _ = host.app.render();
}

/// `mark` sets `text` as the marked composition with the caret after it.
fn mark(host: &mut SyncingHost, text: &str) {
    let caret = Utf16Range::new(text.encode_utf16().count(), 0);
    drive_ime_set_marked_text(host, text.into(), caret, Utf16Range::NOT_FOUND);
}

#[test]
fn preedit_without_a_focused_owner_is_discarded() {
    let mut host = host_with_field(None);
    assert!(host.app.set_focus(None).0);
    drive_ime_set_marked_text(
        &mut host,
        "\u{B4}".into(),
        Utf16Range::new(1, 0),
        Utf16Range::NOT_FOUND,
    );
    assert!(!host.ime.has_marked_text());
}

#[test]
fn a_finished_commit_forgets_its_owner() {
    let mut host = host_with_field(None);
    mark(&mut host, "k");
    drive_ime_unmark_text(&mut host);
    assert_eq!(host.ime.clear_after_panic(), None);
}

#[test]
fn a_full_field_ends_the_preedit_it_rejects() {
    let mut host = host_with_field(Some(1));
    type_key(&mut host, "A");
    mark(&mut host, "x");
    assert!(!host.ime.has_marked_text());
}
