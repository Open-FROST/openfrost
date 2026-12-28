use super::*;

fn key_event(app: &mut App, key: Key, down: bool) {
    app.handle(Event::Key {
        key,
        down,
        mods: Mods::NONE,
    });
    check(app);
}
#[test]
fn signing_and_broadcast_each_need_a_new_press() {
    for key in [Key::Space, Key::Enter] {
        let mut app = prepared();
        for next in ["Sign as 3", "Broadcast", "New payment"] {
            for _ in 0..3 {
                key_event(&mut app, key, true);
            }
            assert!(present(&app, next), "{key:?} skipped {next}");
            key_event(&mut app, key, false);
            if next != "New payment" {
                press(&mut app, Key::Tab);
                assert_eq!(app.focus(), Some(node(&app, Role::Button, next).id));
            }
        }
    }
}

#[test]
fn fresh_refuses_a_conflict_and_keeps_the_wallet_address_warning() {
    let mut app = start(2.);
    let old = fixtures::normal()
        .issuance
        .open_requests()
        .next()
        .unwrap()
        .address;
    let uri = format!("bitcoin:{old}?amount=0.0001");
    fill(&mut app, "Address 1", &uri);
    fill(&mut app, "Amount 1 in sats", "max");
    open(&mut app, "Review");
    open(&mut app, "Use a new address");
    assert!(text(&app, "This wallet address is unavailable."));
    assert!(present(&app, "Use a new address"));
    assert!(text(&app, &uri));
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::TextField, "Address 1").id)
    );
}

#[test]
fn one_device_never_counts_twice() {
    let mut w = fixtures::normal();
    w.signers[1].device_id = w.signers[0].device_id;
    let mut app = wallet(w);
    for step in ["Send", "Fill example", "Review"] {
        open(&mut app, step);
    }
    fill(&mut app, "Transaction label", "Lunch");
    open(&mut app, "Choose signers");
    assert!(!present(&app, "Start demo"));
    assert!(text(&app, "Check the wallet signer threshold."));
}

fn ready_to_choose() -> App {
    let mut app = example();
    fill(&mut app, "Transaction label", "Lunch");
    app
}
#[test]
fn held_space_cannot_choose_a_signer() {
    let mut app = ready_to_choose();
    reach(&mut app, "Choose signers");
    key_event(&mut app, Key::Space, true);
    key_event(&mut app, Key::Space, true);
    assert!(text(&app, "0 selected"));
    key_event(&mut app, Key::Space, false);
}
#[test]
fn a_held_checkbox_toggles_once() {
    let mut app = ready_to_choose();
    open(&mut app, "Choose signers");
    for _ in 0..2 {
        key_event(&mut app, Key::Space, true);
    }
    assert!(text(&app, "1 selected"));
    key_event(&mut app, Key::Space, false);
    press(&mut app, Key::Space);
    assert!(text(&app, "0 selected"));
}
#[test]
fn typing_space_does_not_latch_a_command_during_composition() {
    let mut app = ready_to_choose();
    key_event(&mut app, Key::Space, true);
    app.handle(Event::Text(" ".into()));
    reach(&mut app, "Choose signers");
    press(&mut app, Key::Space);
    assert!(text(&app, "0 selected"));
}

#[test]
fn held_key_cannot_reopen_wallet_status_after_done() {
    for key in [Key::Space, Key::Enter] {
        let mut app = start(1.);
        let id = node(&app, Role::StatusBar, "Wallet status").id;
        act(&mut app, id, A11yAction::Press);
        reach(&mut app, "Done");
        key_event(&mut app, key, true);
        assert_eq!(app.focus(), Some(id));
        key_event(&mut app, key, true);
        assert_eq!(app.focus(), Some(id));
        assert!(!present(&app, "Done"));
    }
}

#[test]
fn native_repeats_from_a_field_cannot_activate_the_rail_status_or_table() {
    let mut app = start(1.);
    fill(&mut app, "Fee rate", "");
    for key in [Key::Space, Key::Enter] {
        assert!(app.allow_key_down(key, false));
        assert!(app.allow_key_down(key, true));
    }
    open(&mut app, COINS);
    for (role, name) in [
        (Role::Navigation, "Wallet sections"),
        (Role::StatusBar, "Wallet status"),
        (Role::Row, "Column headers"),
        (Role::Table, "Coins"),
    ] {
        let id = node(&app, role, name).id;
        assert!(app.set_focus(Some(id)).0);
        for key in [Key::Space, Key::Enter] {
            assert!(!app.allow_key_down(key, true), "{role:?}");
            assert!(app.allow_key_down(key, false));
        }
    }
}

fn invalid_signers(duplicate: bool) -> App {
    let mut w = fixtures::normal();
    if duplicate {
        w.signers[1].device_id = w.signers[0].device_id;
    } else {
        w.threshold = (4, 3);
    }
    let mut app = wallet(w);
    for step in ["Send", "Fill example", "Review"] {
        open(&mut app, step);
    }
    fill(&mut app, "Transaction label", "Lunch");
    open(&mut app, "Choose signers");
    assert!(text(&app, "Check the wallet signer threshold."));
    app
}

#[test]
fn correcting_the_roster_or_threshold_retires_the_warning() {
    for duplicate in [true, false] {
        let mut app = invalid_signers(duplicate);
        let mut invalid = fixtures::normal();
        invalid.threshold = (0, 3);
        let _ = ofw_app::replace_snapshot(&mut app, invalid);
        assert!(text(&app, "Check the wallet signer threshold."));
        let _ = ofw_app::replace_snapshot(&mut app, fixtures::normal());
        assert!(!text(&app, "Check the wallet signer threshold."));
        open(&mut app, "Choose signers");
        assert!(present(&app, "Start demo"));
    }
}

#[test]
fn a_roster_refresh_keeps_finish_until_the_mark_ends() {
    let mut app = invalid_signers(true);
    fill(&mut app, "Transaction label", "");
    app.handle(Event::ImePreedit {
        text: "!".into(),
        caret: 1,
    });
    open(&mut app, "Choose signers");
    assert!(text(&app, "Finish editing the field first."));
    let _ = ofw_app::replace_snapshot(&mut app, fixtures::normal());
    assert!(text(&app, "Finish editing the field first."));
    let label = node(&app, Role::TextField, "Transaction label").id;
    let _ = app.cancel_composition(label);
    assert!(!text(&app, "Finish editing the field first."));
    assert!(!text(&app, "Check the wallet signer threshold."));
    assert!(!present(&app, "Start demo"));
}
