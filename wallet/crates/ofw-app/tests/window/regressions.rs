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

#[test]
fn held_release_after_keyboard_activation_never_reverses_the_command() {
    let mut app = on_coins(fixtures::normal());
    press(&mut app, Key::Space);
    for (before, after, key) in [
        ("Freeze", "Unfreeze", Key::Enter),
        ("Unfreeze", "Freeze", Key::Space),
    ] {
        let button = node(&app, Role::Button, before);
        let at = Point::new(button.bounds.x + 10.0, button.bounds.y + 10.0);
        let button = MouseButton::Left;
        let mods = Mods::NONE;
        app.handle(Event::MouseDown {
            at,
            button,
            mods,
            clicks: 1,
        });
        press(&mut app, key);
        let next = node(&app, Role::Button, after).id;
        assert_eq!(app.focus(), Some(next));
        app.handle(Event::MouseMove { at, mods });
        app.handle(Event::MouseUp { at, button, mods });
        check(&app);
        assert_eq!(app.focus(), Some(node(&app, Role::Button, after).id));
    }
}

#[test]
fn keyboard_coin_menu_selects_the_active_row_before_freezing() {
    for (key, shift) in [(Key::Menu, false), (Key::F10, true)] {
        let mut app = on_coins(fixtures::normal());
        app.handle(Event::Key {
            key,
            mods: Mods {
                shift,
                ..Mods::NONE
            },
            down: true,
        });
        assert!(!node(&app, Role::MenuItem, "Freeze")
            .states
            .contains(States::DISABLED));
        press(&mut app, Key::Enter);
        assert!(row_has(&app, "Row 1", "Frozen"));
        assert!(node(&app, Role::Row, "Row 1")
            .states
            .contains(States::SELECTED));
    }
}

#[test]
fn all_hidden_character_families_fail_both_label_checks() {
    for c in [
        '\u{ad}',
        '\u{34f}',
        '\u{fe0f}',
        '\u{115f}',
        '\u{3164}',
        '\u{ffa0}',
        '\u{fff9}',
        '\u{600}',
        '\u{e0100}',
        '\u{149}',
        '\u{e000}',
    ] {
        for raw in [c.to_string(), format!(" \t{c}\n ")] {
            let mut book = ofw_app::Issuance::default();
            assert_eq!(book.open(&raw), Err(ofw_app::IssueError::Label), "{c:?}");
            let mut w = fixtures::normal();
            w.coins[0].label = Some(raw.clone());
            let mut app = wallet(w);
            open(&mut app, "Coins, 2 need a label");
            assert!(row_has(&app, "Row 1", "Needs a label"));
            let valid = format!("A{raw}");
            assert_eq!(book.open(&valid).unwrap().label.as_ref(), Some(&valid));
        }
    }
}

#[test]
fn lone_marks_never_identify_a_payment_or_coin() {
    for mark in ['\u{05B0}', '\u{064E}'] {
        let mut w = fixtures::normal();
        let empty = format!(" {mark}\t");
        assert!(w.issuance.open(&mark.to_string()).is_err());
        assert!(w.issuance.open(&empty).is_err());
        assert!(w.issuance.open(&format!("A{mark}")).is_ok());
        w.coins[1].label = Some(empty);
        let app = wallet(w);
        node(&app, Role::Button, "Coins, 2 need a label");
    }
}
