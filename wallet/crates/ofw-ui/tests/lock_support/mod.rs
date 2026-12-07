//! `assert_locked` checks that an ambiguous build locked the window, and `assert_input_dropped`
//! checks that no input reaches a widget while the lock lasts.

#![allow(dead_code)]

use ofw_ui::{
    A11yAction, A11yResult, App, Event, Handled, Key, Mods, MouseButton, NodeId, Point, Role,
};

use crate::publisher_support::{writes_clipboard, SECRET};
use crate::secret_support::holds_secret;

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
    let texts = (&root.description, &root.value, &root.text);
    assert_eq!(texts, (&None, &None, &None), "the root holds text");
    assert!(!holds_secret(&snap, SECRET), "the secret stayed");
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
