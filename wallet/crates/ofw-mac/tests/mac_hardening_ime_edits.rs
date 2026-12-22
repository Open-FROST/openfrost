//! Regression tests proving, against a host that syncs after every event as the native host does,
//! that a composition without a focused owner, in a full field or in a field that can no longer
//! take it does not linger, and that a finished commit forgets the owner kept for panic recovery.
//! An editable field that publishes no `TextInfo` keeps its composition, also when it sets its
//! text through an action, and commits it on a replacement of its marked range only.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_mac::text_input::{
    drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_set_marked_text, drive_ime_sync_focus, drive_ime_unmark_text,
    marked_range_from_snapshot, ImeDriverHost, ImeState, TextInputHost, Utf16Range,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, TextField, Theme,
    Widget,
};

/// `SyncingHost` syncs [`ImeState`] after every dispatched event, as the native host does through
/// its per-step focus sync.
struct SyncingHost {
    app: App,
    ime: ImeState,
}

impl TextInputHost for SyncingHost {
    fn refuse_ime_edit(&mut self, text: &str, range: Option<(usize, usize)>, marked: bool) -> bool {
        self.app.refuse_ime_edit(text, range, marked).is_some()
    }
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
    host_with(Box::new(field), id)
}

fn host_with(field: Box<dyn Widget>, id: NodeId) -> SyncingHost {
    let mut app = App::new(Box::new(Column::new().push_boxed(field)), Theme::light());
    app.resize(Size::new(300.0, 100.0), 1.0);
    assert!(app.set_focus(Some(id)).0);
    SyncingHost {
        app,
        ime: ImeState::new(),
    }
}

/// `BareField` is a text field that takes compositions but publishes no `TextInfo`. The test
/// sets its states and whether it advertises setting its text through an action.
struct BareField {
    id: NodeId,
    events: Rc<RefCell<Vec<Event>>>,
    states: Rc<Cell<States>>,
    set_text: bool,
}

/// `Bare` holds a host focused on a `BareField` and the field's shared event log and states.
struct Bare {
    id: NodeId,
    host: SyncingHost,
    events: Rc<RefCell<Vec<Event>>>,
    states: Rc<Cell<States>>,
}

fn bare_host(set_text: bool) -> Bare {
    let (id, events) = (NodeId::next(), Rc::new(RefCell::new(Vec::new())));
    let states = Rc::new(Cell::new(States::FOCUSABLE | States::EDITABLE));
    let field = BareField {
        id,
        events: Rc::clone(&events),
        states: Rc::clone(&states),
        set_text,
    };
    let host = host_with(Box::new(field), id);
    Bare {
        id,
        host,
        events,
        states,
    }
}

impl Widget for BareField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 28.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.events.borrow_mut().push(ev.clone());
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "F",
            b.bounds(Size::new(120.0, 28.0)),
        );
        node.states = self.states.get();
        node.actions.set_text = self.set_text;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn a_refused_replacement_cannot_linger_in_the_native_marked_buffer() {
    let field = TextField::new().with_validator(|s| {
        if s == "denied" {
            Err("Refused.")
        } else {
            Ok(())
        }
    });
    let id = field.id();
    let mut host = host_with(Box::new(field), id);
    mark(&mut host, "ordinary");
    mark(&mut host, "denied");
    assert_eq!(host.ime.marked_text(), None);
    drive_ime_unmark_text(&mut host);
    let snapshot = host.snapshot();
    let info = snapshot.node(id).unwrap().text.as_ref().unwrap();
    assert!(info.value.is_empty() && info.marked_range.is_none());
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

fn committed(events: &RefCell<Vec<Event>>, want: &str) -> bool {
    let hit = |ev: &Event| matches!(ev, Event::ImeCommit(text) if text == want);
    events.borrow().iter().any(hit)
}

#[test]
fn an_editable_field_without_text_info_keeps_its_composition() {
    for set_text in [false, true] {
        let mut bare = bare_host(set_text);
        mark(&mut bare.host, "ni");
        assert!(bare.host.ime.has_marked_text(), "set_text {set_text}");
        drive_ime_unmark_text(&mut bare.host);
        assert!(committed(&bare.events, "ni"), "set_text {set_text}");
    }
}

#[test]
fn a_replacement_of_the_marked_range_commits_in_a_field_without_text_info() {
    let mut bare = bare_host(false);
    mark(&mut bare.host, "ni");
    let marked = marked_range_from_snapshot(&bare.host.snapshot(), &bare.host.ime);
    assert_eq!(marked, Utf16Range::new(0, 2));
    drive_ime_insert_text(&mut bare.host, "\u{4F60}".into(), marked);
    assert!(!bare.host.ime.has_marked_text());
    assert!(committed(&bare.events, "\u{4F60}"));
}

#[test]
fn another_replacement_range_inserts_nothing_in_a_field_without_text_info() {
    // The marked range is (0, 2): a wrong start with the right length must not match it either.
    let ranges = [(1, 1), (0, 1), (9, 1), (1, 2), (9, 2)];
    for range in ranges.map(|(at, len)| Utf16Range::new(at, len)) {
        let mut bare = bare_host(false);
        mark(&mut bare.host, "ni");
        assert!(
            bare.host.ime.has_marked_text(),
            "{range:?} starts composing"
        );
        drive_ime_insert_text(&mut bare.host, "o".into(), range);
        assert!(
            !bare.host.ime.has_marked_text(),
            "{range:?} leaves no composition"
        );
        // A composition left pending would commit here.
        drive_ime_unmark_text(&mut bare.host);
        let inserts = |ev: &Event| {
            matches!(
                ev,
                Event::ImeCommit(_) | Event::ImeReplace { .. } | Event::Text(_)
            )
        };
        assert!(!bare.events.borrow().iter().any(inserts), "{range:?}");
    }
}

#[test]
fn a_field_that_can_no_longer_edit_ends_its_composition() {
    // `App` moves focus off a disabled field, and focus moves end compositions already.
    let locked = [
        States::FOCUSABLE | States::EDITABLE | States::READ_ONLY,
        States::FOCUSABLE,
    ];
    for states in locked {
        let mut bare = bare_host(false);
        mark(&mut bare.host, "ni");
        bare.states.set(states);
        bare.host.app.republish();
        assert_eq!(
            bare.host.app.focus(),
            Some(bare.id),
            "{states:?} keeps focus"
        );
        assert!(drive_ime_sync_focus(&mut bare.host), "{states:?}");
        assert!(!bare.host.ime.has_marked_text(), "{states:?}");
        let cancel = |ev: &Event| matches!(ev, Event::ImePreedit { text, .. } if text.is_empty());
        assert!(bare.events.borrow().iter().any(cancel), "{states:?}");
    }
}
