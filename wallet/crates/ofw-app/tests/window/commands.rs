use super::*;
use ofw_ui::{MouseButton, Point};

fn key(app: &mut App, key: Key, mods: Mods) {
    app.handle(Event::Key {
        key,
        mods,
        down: true,
    });
    check(app);
}

fn settings(app: &mut App) {
    key(
        app,
        Key::Char(','),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
}

#[test]
fn cycle_landmarks_both_ways_and_resume_on_the_selected_row() {
    let mut app = on_coins(fixtures::normal());
    let table = app.focus().unwrap();
    let rail = node(&app, Role::Navigation, "Wallet sections").id;
    let header = node(&app, Role::Button, "Name").id;
    let status = node(&app, Role::StatusBar, "Wallet status").id;
    press(&mut app, Key::Space);
    for expected in [status, rail, header, table] {
        press(&mut app, Key::F6);
        assert_eq!(app.focus(), Some(expected));
    }
    for expected in [header, rail, status, table] {
        key(
            &mut app,
            Key::F6,
            Mods {
                shift: true,
                ..Mods::NONE
            },
        );
        assert_eq!(app.focus(), Some(expected));
    }
    assert!(node(&app, Role::Row, "Row 1")
        .states
        .contains(States::SELECTED));
}

#[test]
fn command_comma_opens_settings_even_from_the_label_field() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let label = node(&app, Role::TextField, "Payment label").id;
    act(&mut app, label, A11yAction::Focus);
    settings(&mut app);
    assert!(node(&app, Role::Button, "Settings")
        .states
        .contains(States::CURRENT));
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::Navigation, "Wallet sections").id)
    );
    for _ in 0..2 {
        press(&mut app, Key::F6);
    }
    assert_eq!(app.focus(), Some(node(&app, Role::Button, "Backend").id));
}

#[test]
fn window_commands_stay_out_of_menus_and_dialogs() {
    let mut app = on_coins(fixtures::normal());
    let table = app.focus();
    press(&mut app, Key::Menu);
    for _ in 0..2 {
        let focus = app.focus();
        press(&mut app, Key::F6);
        settings(&mut app);
        assert_eq!(app.focus(), focus);
        node(&app, Role::Main, "Coins");
        press(&mut app, Key::Escape);
        if app.focus() == table {
            open(&mut app, "Name");
        }
    }
    assert_eq!(app.focus(), Some(node(&app, Role::Button, "Name").id));
}

fn click(app: &mut App, at: Point) {
    let button = MouseButton::Left;
    let mods = Mods::NONE;
    app.handle(Event::MouseDown {
        at,
        button,
        mods,
        clicks: 1,
    });
    app.handle(Event::MouseUp { at, button, mods });
    check(app);
}

#[test]
fn clicks_outside_both_menus_only_dismiss_and_restore() {
    let mut app = wallet(fixtures::normal());
    for (button, title) in [(COINS, "Coins"), ("Addresses", "Addresses")] {
        open(&mut app, button);
        let table = node(&app, Role::Table, title).id;
        act(&mut app, table, A11yAction::Focus);
        for (role, name) in [
            (Role::Button, "Send"),
            (Role::Button, "Name"),
            (Role::StatusBar, "Wallet status"),
        ] {
            let b = node(&app, role, name).bounds;
            press(&mut app, Key::Menu);
            assert_ne!(app.focus(), Some(table));
            click(&mut app, Point::new(b.x + b.w / 2.0, b.y + b.h / 2.0));
            assert_eq!(app.focus(), Some(table), "{title} {name}");
            assert!(!app
                .a11y_snapshot()
                .nodes
                .iter()
                .any(|n| matches!(n.role, Role::Menu | Role::Dialog)));
            node(&app, Role::Main, title);
        }
    }
}

fn back(app: &mut App) {
    key(
        app,
        Key::F6,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
}
#[test]
fn cycle_resumes_after_tab_or_direct_focus_moves() {
    let mut app = on_coins(fixtures::normal());
    let table = app.focus();
    press(&mut app, Key::Space);
    let details = node(&app, Role::Button, "ID").id;
    act(&mut app, details, A11yAction::Focus);
    press(&mut app, Key::Tab);
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::StatusBar, "Wallet status").id)
    );
    back(&mut app);
    assert_eq!(app.focus(), Some(details));
    act(&mut app, table.unwrap(), A11yAction::Focus);
    let header = node(&app, Role::Button, "Name").id;
    act(&mut app, header, A11yAction::Focus);
    press(&mut app, Key::F6);
    assert_eq!(app.focus(), table);
}
#[test]
fn short_window_skips_a_hidden_name_in_both_directions() {
    let mut app = wallet(fixtures::normal());
    app.set_theme(ofw_ui::Theme::light().with_text_scale(2.0));
    app.resize(ofw_ui::Size::new(840.0, 90.0), 1.0);
    let rail = app.focus();
    assert!(!app.a11y_snapshot().nodes.iter().any(|n| n.name == "Name"));
    press(&mut app, Key::F6);
    assert_ne!(app.focus(), rail);
    back(&mut app);
    assert_eq!(app.focus(), rail);
}
