#![forbid(unsafe_code)]

#[path = "window/addresses.rs"]
mod addresses;
#[path = "window/keyboard.rs"]
mod keyboard;
#[path = "window/keys.rs"]
mod keys;
#[path = "window/receive.rs"]
mod receive;
#[path = "window/regressions.rs"]
mod regressions;
#[path = "window/reuse.rs"]
mod reuse;
#[path = "window/scale.rs"]
mod scale;
#[path = "window/tree.rs"]
mod tree;

use ofw_app::{fixtures, wallet, WalletSnapshot};
use ofw_ui::{
    A11yAction, A11yNode, A11yResult, A11yValue, App, Event, Key, Mods, NodeId, Role, States,
};

const COINS: &str = "Coins, 1 needs a label";

fn node(app: &App, role: Role, name: &str) -> A11yNode {
    app.a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.role == role && n.name == name)
        .unwrap_or_else(|| panic!("missing {role:?} {name}"))
}

fn check(app: &App) {
    assert!(!app.is_locked());
    app.a11y_snapshot().validate().unwrap();
}

fn press(app: &mut App, key: Key) {
    for down in [true, false] {
        app.handle(Event::Key {
            key,
            mods: Mods::NONE,
            down,
        });
    }
    check(app);
}

fn act(app: &mut App, id: NodeId, action: A11yAction) {
    assert_eq!(app.perform_a11y(id, action, None).0, A11yResult::Handled);
    check(app);
}

fn open(app: &mut App, section: &str) {
    let id = node(app, Role::Button, section).id;
    act(app, id, A11yAction::Press);
}

fn text(app: &App, value: &str) -> bool {
    app.a11y_snapshot()
        .nodes
        .iter()
        .any(|n| matches!(&n.value, Some(A11yValue::Text(s)) if s == value))
}

fn row_has(app: &App, name: &str, value: &str) -> bool {
    let snap = app.a11y_snapshot();
    node(app, Role::Row, name)
        .children
        .iter()
        .any(|&id| matches!(&snap.node(id).unwrap().value, Some(A11yValue::Text(s)) if s == value))
}

fn on_coins(w: WalletSnapshot) -> App {
    let mut app = wallet(w);
    for _ in 0..4 {
        press(&mut app, Key::Down);
    }
    press(&mut app, Key::Enter);
    assert!(node(&app, Role::Button, COINS)
        .states
        .contains(States::CURRENT));
    press(&mut app, Key::Tab);
    press(&mut app, Key::Tab);
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::Row, "Column headers").id)
    );
    press(&mut app, Key::Tab);
    assert_eq!(app.focus(), Some(node(&app, Role::Table, "Coins").id));
    app
}

#[path = "window/width.rs"]
mod width;

#[path = "window/details.rs"]
mod details;

#[path = "window/commands.rs"]
mod commands;

#[path = "window/updates.rs"]
mod updates;

#[path = "window/paging.rs"]
mod paging;

#[path = "window/signers.rs"]
mod signers;

#[path = "window/send.rs"]
mod send;

#[path = "window/round3_focus.rs"]
mod round3_focus;

#[path = "window/labels.rs"]
mod labels;

#[path = "window/settings.rs"]
mod settings;

#[path = "window/position.rs"]
mod position;

#[path = "window/private.rs"]
mod private;
