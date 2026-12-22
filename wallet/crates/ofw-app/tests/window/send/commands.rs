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
fn fresh_refuses_a_conflict_and_focuses_the_amount() {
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
    assert!(text(&app, "Check the amount and payment link."));
    assert!(text(&app, &uri));
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::TextField, "Amount 1 in sats").id)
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
