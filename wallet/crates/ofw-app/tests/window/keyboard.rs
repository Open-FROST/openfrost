use super::*;
use ofw_ui::{MouseButton, Point};

#[test]
fn arrows_and_enter_replace_the_single_main_in_rail_order() {
    let mut app = wallet(fixtures::normal());
    for title in [
        "Transactions",
        "Send",
        "Receive",
        "Addresses",
        "Coins",
        "Signers",
        "Settings",
    ] {
        press(&mut app, Key::Enter);
        let snap = app.a11y_snapshot();
        let mut main = snap.nodes.iter().filter(|n| n.role == Role::Main);
        assert_eq!(main.next().unwrap().name, title);
        assert!(main.next().is_none());
        let current = snap
            .nodes
            .iter()
            .filter(|n| n.states.contains(States::CURRENT));
        assert_eq!(current.count(), 1);
        if !matches!(title, "Transactions" | "Coins" | "Receive" | "Addresses") {
            assert!(!snap.nodes.iter().any(|n| n.role == Role::Table));
            assert!(snap.to_json().contains("later phase"));
        }
        press(&mut app, Key::Down);
    }
}

#[test]
fn button_follows_selection_and_local_freezes_survive_navigation() {
    let mut app = on_coins(fixtures::normal());
    press(&mut app, Key::Down);
    press(&mut app, Key::Tab);
    assert_eq!(app.focus(), Some(node(&app, Role::Button, "Freeze").id));
    press(&mut app, Key::Enter);
    assert!(row_has(&app, "Row 2", "Frozen"));
    assert_eq!(app.focus(), Some(node(&app, Role::Button, "Unfreeze").id));
    press(&mut app, Key::Space);
    assert!(row_has(&app, "Row 2", "Available"));
    press(&mut app, Key::Enter);
    press(&mut app, Key::F6);
    press(&mut app, Key::F6);
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::Navigation, "Wallet sections").id)
    );
    press(&mut app, Key::Home);
    press(&mut app, Key::Enter);
    node(&app, Role::Main, "Transactions");
    open(&mut app, COINS);
    assert!(row_has(&app, "Row 2", "Frozen"));
    assert!(row_has(&app, "Row 1", "Available"));
}

#[test]
fn multiple_selection_disables_single_coin_commands() {
    let mut app = on_coins(fixtures::normal());
    app.handle(Event::Key {
        key: Key::Char('a'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    });
    check(&app);
    let button = node(&app, Role::Button, "Freeze");
    assert!(button.states.contains(States::DISABLED));
    assert!(!button.actions.press);
}

#[test]
fn sorting_keeps_the_command_bound_to_the_selected_record() {
    let mut app = on_coins(fixtures::normal());
    press(&mut app, Key::Down);
    let selected = node(&app, Role::Row, "Row 2").id;
    let amount = node(&app, Role::ColumnHeader, "Amount").id;
    act(&mut app, amount, A11yAction::Press);
    let snap = app.a11y_snapshot();
    let row = snap.node(selected).unwrap();
    assert!(row.states.contains(States::SELECTED));
    assert_ne!(row.name, "Row 2");
    let freeze = node(&app, Role::Button, "Freeze").id;
    act(&mut app, freeze, A11yAction::Press);
    assert!(row_has(&app, &row.name, "Frozen"));
    assert!(row_has(&app, &row.name, "Client deposit"));
}

#[test]
fn menu_and_escape_restore_focus_without_activating_the_wrong_row() {
    let mut app = on_coins(fixtures::normal());
    let focus = app.focus();
    press(&mut app, Key::Down);
    press(&mut app, Key::Menu);
    node(&app, Role::MenuItem, "Freeze");
    press(&mut app, Key::Escape);
    assert_eq!(app.focus(), focus);
    assert!(row_has(&app, "Row 2", "Available"));
    press(&mut app, Key::Menu);
    press(&mut app, Key::Enter);
    assert_eq!(app.focus(), focus);
    assert!(row_has(&app, "Row 2", "Frozen"));
}

#[test]
fn right_click_selects_the_coin_before_offering_the_command() {
    let mut app = on_coins(fixtures::normal());
    let row = node(&app, Role::Row, "Row 3").bounds;
    app.handle(Event::MouseDown {
        button: MouseButton::Right,
        mods: Mods::NONE,
        clicks: 1,
        at: Point::new(row.x + 10.0, row.y + row.h / 2.0),
    });
    check(&app);
    let id = node(&app, Role::MenuItem, "Unfreeze").id;
    act(&mut app, id, A11yAction::Press);
    assert!(row_has(&app, "Row 3", "Available"));
}

#[test]
fn end_and_home_reach_the_extremes_of_a_virtual_table() {
    let w = fixtures::hostile();
    let last = format!("Row {}", w.coins.len());
    let mut app = on_coins(w);
    for (key, name) in [(Key::End, last.as_str()), (Key::Home, "Row 1")] {
        press(&mut app, key);
        let row = node(&app, Role::Row, name);
        assert_eq!(app.a11y_snapshot().active_descendant, Some(row.id));
        assert_eq!(row.children.len(), 4);
        assert!(row.states.contains(States::SELECTED));
    }
}

#[test]
fn keyboard_sort_and_navigation_reach_every_transaction() {
    let w = fixtures::normal();
    let count = w.transactions.len();
    let mut app = wallet(w);
    press(&mut app, Key::Tab);
    press(&mut app, Key::Tab);
    press(&mut app, Key::Enter);
    assert!(row_has(&app, "Row 1", "Opening transfer"));
    press(&mut app, Key::Tab);
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::Table, "Transactions").id)
    );
    press(&mut app, Key::Home);
    for index in 1..=count {
        let row = node(&app, Role::Row, &format!("Row {index}"));
        assert!(row.states.contains(States::SELECTED));
        assert_eq!(app.a11y_snapshot().active_descendant, Some(row.id));
        press(&mut app, Key::Down);
    }
}

#[test]
fn a_pointer_press_and_release_toggles_only_the_selected_coin() {
    let mut app = on_coins(fixtures::normal());
    press(&mut app, Key::Space);
    let button = node(&app, Role::Button, "Freeze").bounds;
    let at = Point::new(button.x + button.w / 2.0, button.y + button.h / 2.0);
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert!(row_has(&app, "Row 1", "Available"));
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    check(&app);
    assert!(row_has(&app, "Row 1", "Frozen"));
    assert!(row_has(&app, "Row 2", "Available"));
}
