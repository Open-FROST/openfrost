use super::*;

use ofw_app::{mark_paid, replace_snapshot};
fn manual() -> App {
    let mut app = start(2.);
    for step in [
        "Fill example",
        "Coin control",
        "Pick 4",
        "Use coins",
        "Review",
    ] {
        open(&mut app, step);
    }
    fill(&mut app, "Transaction label", "Lunch");
    fill(&mut app, "Input 1 label", "Old");
    app
}
#[test]
fn refresh_retains_unsigned_and_saved_drafts_on_every_page() {
    for page in [
        "Transactions",
        "Signers",
        "Settings",
        "Receive",
        "Addresses",
        COINS,
    ] {
        let mut app = example();
        open(&mut app, "Save draft");
        open(&mut app, "Fill example");
        open(&mut app, page);
        let _ = replace_snapshot(&mut app, fixtures::normal());
        open(&mut app, "Send");
        assert!(present(&app, "Resume draft 1"), "{page}");
        assert!(text(&app, DEST));
        open(&mut app, "Review");
        assert!(text(&app, "Recipient address reused"));
    }
}
#[test]
fn an_old_note_never_overwrites_a_current_label() {
    let mut app = manual();
    open(&mut app, "Save draft");
    let mut w = fixtures::normal();
    w.coins[3].label = Some("Newer".into());
    let _ = replace_snapshot(&mut app, w);
    for name in [
        "Resume draft 1",
        "Review",
        "Choose signers",
        "Payment details",
        "Input 1 label",
    ] {
        open(&mut app, name);
    }
    assert!(text(&app, "Newer"));
    assert!(!text(&app, "Old"));
}
fn closed(app: &App) {
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Dialog));
    assert!(app
        .focus()
        .is_some_and(|id| app.a11y_snapshot().node(id).is_some()));
    assert!(present(app, "Review"));
}
#[test]
fn payment_closes_stale_inspection_and_returns_focus() {
    let mut app = start(2.);
    let w = fixtures::normal();
    let next = w.issuance.highest_issued(Chain::Receive).unwrap() + 1;
    fill(
        &mut app,
        "Address 1",
        w.issuance.open_requests().next().unwrap().address,
    );
    fill(&mut app, "Amount 1 in sats", "5000");
    for n in [
        "Review",
        "Use a new address",
        "Review",
        "Payment details",
        "Address 1",
    ] {
        open(&mut app, n);
    }
    let _ = mark_paid(&mut app, next);
    check(&app);
    closed(&app);
}
#[test]
fn a_removed_input_closes_its_reader_and_focus_has_a_live_target() {
    let mut app = example();
    open(&mut app, "Payment details");
    open(&mut app, "Input 1 ID");
    let mut w = fixtures::normal();
    w.coins.clear();
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    closed(&app);
}
#[test]
fn stale_coin_reader_closes_and_focus_survives() {
    let mut app = start(2.);
    open(&mut app, "Coin control");
    open(&mut app, "Label 1");
    let mut w = fixtures::normal();
    w.coins.remove(0);
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Dialog));
    assert!(app.focus().is_some());
}
