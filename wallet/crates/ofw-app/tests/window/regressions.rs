use super::*;
use ofw_ui::{MouseButton, Point};

#[test]
fn held_freeze_cannot_follow_an_accessibility_selection() {
    let mut app = on_coins(fixtures::normal());
    press(&mut app, Key::Space);
    let bounds = node(&app, Role::Button, "Freeze").bounds;
    let at = Point::new(bounds.x + 10.0, bounds.y + 10.0);
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    let other = node(&app, Role::Row, "Row 2").id;
    act(&mut app, other, A11yAction::Select);
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    check(&app);
    assert!(row_has(&app, "Row 1", "Available"));
    assert!(row_has(&app, "Row 2", "Available"));
}

#[test]
fn held_reopen_cannot_follow_an_accessibility_selection() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let first = node(&app, Role::Row, "Row 1").id;
    act(&mut app, first, A11yAction::Select);
    let bounds = node(&app, Role::Button, "Reopen request").bounds;
    let at = Point::new(bounds.x + 10.0, bounds.y + 10.0);
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    let other = node(&app, Role::Row, "Row 2").id;
    act(&mut app, other, A11yAction::Select);
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    check(&app);
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Image));
}
