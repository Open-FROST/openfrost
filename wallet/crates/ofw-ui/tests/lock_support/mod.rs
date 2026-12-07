//! `assert_locked` checks that an ambiguous build locked the window, and `assert_input_dropped`
//! checks that no input reaches a widget while the lock lasts. `assert_no_secret_text` reads the
//! text each event carries, because the `Debug` form of an event hides typed text.

#![allow(dead_code)]

use ofw_ui::{
    A11yAction, A11yEvent, A11yResult, App, Event, Handled, Key, Mods, MouseButton, NodeId, Point,
    Role,
};

use crate::publisher_support::{writes_clipboard, SECRET};

/// `assert_locked` checks that the published tree holds only a window root, without children,
/// actions, focus or the secret. It reads each text the root and the pending events carry.
pub fn assert_locked(app: &App) {
    assert!(app.is_locked(), "the ambiguous build published");
    let snap = app.a11y_snapshot();
    snap.validate().expect("the locked tree is valid");
    let [root] = snap.nodes.as_slice() else {
        panic!("a node beside the window root stayed");
    };
    assert_eq!((root.id, root.role), (snap.root, Role::Window));
    assert!(root.children.is_empty() && root.actions.is_empty());
    assert_eq!(snap.focus, None, "a node kept focus");
    assert!(
        !root.name.contains(SECRET),
        "the root's name holds the secret"
    );
    let texts = (&root.description, &root.value, &root.text);
    assert_eq!(texts, (&None, &None, &None), "the root holds text");
    assert_no_secret_text(&snap.events);
}

/// `event_text` gives the text `event` carries, or `None` for an event without text. It names every
/// kind of event, so a new kind must say whether it carries text.
pub fn event_text(event: &A11yEvent) -> Option<&str> {
    match event {
        A11yEvent::TextChanged { inserted, .. } => Some(inserted),
        A11yEvent::CompositionUpdated { text, .. } => Some(text),
        A11yEvent::CompositionCommitted { text, .. } => Some(text),
        A11yEvent::Announcement(announcement) => Some(&announcement.text),
        A11yEvent::FocusChanged(_)
        | A11yEvent::ActiveDescendantChanged { .. }
        | A11yEvent::NameChanged(_)
        | A11yEvent::ValueChanged(_)
        | A11yEvent::StateChanged(_)
        | A11yEvent::SelectionChanged(_)
        | A11yEvent::Created(_)
        | A11yEvent::Destroyed(_)
        | A11yEvent::Reordered(_)
        | A11yEvent::CaretChanged { .. }
        | A11yEvent::SelectionTextChanged { .. }
        | A11yEvent::RowExpanded(_)
        | A11yEvent::RowCollapsed(_) => None,
    }
}

/// `assert_no_secret_text` checks that no event in `events` carries the secret in its text.
pub fn assert_no_secret_text(events: &[A11yEvent]) {
    let texts = events.iter().filter_map(event_text);
    let leaks = texts.filter(|text| text.contains(SECRET)).count();
    assert_eq!(leaks, 0, "{leaks} events kept the secret");
}

/// `inputs` lists one event of each kind that reaches a widget.
fn inputs() -> Vec<Event> {
    let (at, mods) = (Point::new(10.0, 10.0), Mods::NONE);
    vec![
        Event::Key {
            key: Key::Escape,
            mods,
            down: true,
        },
        Event::Text("a".into()),
        Event::Paste("a".into()),
        Event::ImeCommit("a".into()),
        Event::MenuCommand(1),
        Event::MouseDown {
            at,
            button: MouseButton::Left,
            mods,
            clicks: 1,
        },
        Event::Scroll {
            dx: 0.0,
            dy: 4.0,
            at,
        },
    ]
}

/// `assert_input_dropped` sends each kind of input, and each targeted call on `ids` and on the
/// window root. No widget may take any of them, and no clipboard write may pass.
pub fn assert_input_dropped(app: &mut App, ids: &[NodeId]) {
    for ev in inputs() {
        let (handled, fx) = app.handle_event(ev);
        assert_eq!(handled, Handled::No, "a widget took input while locked");
        assert!(!writes_clipboard(&fx), "a write passed while locked");
    }
    let root = app.a11y_snapshot().root;
    for &id in ids.iter().chain([&root]) {
        let (handled, fx) = app.deliver_to(id, Event::MenuCommand(1));
        assert_eq!(handled, Handled::No, "deliver_to reached a widget");
        assert!(!writes_clipboard(&fx));
        let (result, fx) = app.perform_a11y(id, A11yAction::Press, None);
        assert_ne!(result, A11yResult::Handled, "an action reached a widget");
        assert!(!writes_clipboard(&fx));
    }
}
