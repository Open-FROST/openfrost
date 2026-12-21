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

#[test]
fn over_cap_and_overflow_balances_are_invalid() {
    for amount in [ofw_ui::MAX_BTC_SATS, u64::MAX] {
        let mut w = fixtures::normal();
        w.balance.confirmed = amount;
        w.balance.unconfirmed = 1;
        let app = wallet(w);
        assert_eq!(
            node(&app, Role::Text, "Wallet balance").value,
            Some(A11yValue::Int {
                value: None,
                text: "Amount invalid".into()
            })
        );
    }
}

#[test]
fn mainnet_hides_the_developer_badge() {
    let mut w = fixtures::empty();
    w.network = ofw_app::NetworkKind::Mainnet;
    assert!(!text(&wallet(w), "Mainnet network"));
}

#[test]
fn invisible_labels_do_not_satisfy_the_badge_rule() {
    let mut w = fixtures::normal();
    for (coin, raw) in w
        .coins
        .iter_mut()
        .zip([" \r\n\t", "\u{202e}\u{2069}", "\u{200b}\0"])
    {
        coin.label = Some(raw.into());
    }
    let mut app = wallet(w);
    open(&mut app, "Coins, 4 need a label");
    for i in 1..=4 {
        assert!(row_has(&app, &format!("Row {i}"), "Needs a label"));
    }
}
