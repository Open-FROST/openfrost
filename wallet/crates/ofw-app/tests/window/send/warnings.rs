use super::composition::set_field;
use super::*;
use ofw_app::replace_snapshot;

const ADDRESS: &str = "Address 1";
const AMOUNT: &str = "Amount 1 in sats";
const BAD_ADDRESS: &str = "Enter a valid signet address or link.";
const BAD_AMOUNT: &str = "Check the amount and payment link.";
const DUST: &str = "Amount below the dust limit.";
const CHANGED: &str = "Payment changed. Review it again.";
const EXHAUSTED: &str = "No fresh demo addresses remain.";

fn warned(app: &App, field: &str, message: &str) {
    let snap = app.a11y_snapshot();
    let n = node(app, Role::TextField, field);
    assert!(text(app, message), "{field} should show {message}");
    assert!(n.states.contains(States::INVALID));
    assert_eq!(n.relations.described_by.len(), 1);
    let hint = snap.node(n.relations.described_by[0]).unwrap();
    assert_eq!(hint.value, Some(A11yValue::Text(message.into())));
}

#[test]
fn typing_keeps_the_address_warning_until_the_next_problem() {
    let mut app = start(1.);
    fill(&mut app, ADDRESS, "bad");
    open(&mut app, "Review");
    warned(&app, ADDRESS, BAD_ADDRESS);
    app.handle(Event::Text("x".into()));
    warned(&app, ADDRESS, BAD_ADDRESS);
    set_field(&mut app, ADDRESS, DEST);
    assert!(!text(&app, BAD_ADDRESS));
    warned(&app, AMOUNT, BAD_AMOUNT);
    assert!(!node(&app, Role::TextField, ADDRESS)
        .states
        .contains(States::INVALID));
    open(&mut app, "Coin control");
    assert!(!text(&app, BAD_AMOUNT));
    open(&mut app, "Use coins");
    warned(&app, AMOUNT, BAD_AMOUNT);
}

#[test]
fn typing_in_a_valid_field_brings_back_the_warning_without_a_press() {
    let mut app = start(1.);
    open(&mut app, "Review");
    open(&mut app, "Fill example");
    assert!(!text(&app, BAD_ADDRESS));
    let id = node(&app, Role::TextField, ADDRESS).id;
    act(&mut app, id, A11yAction::Focus);
    app.handle(Event::Text("x".into()));
    warned(&app, ADDRESS, BAD_ADDRESS);
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn increasing_an_amount_below_dust_keeps_the_warning() {
    let mut app = start(1.);
    fill(&mut app, ADDRESS, DEST);
    fill(&mut app, AMOUNT, "1");
    open(&mut app, "Review");
    warned(&app, AMOUNT, DUST);
    app.handle(Event::Text("0".into()));
    warned(&app, AMOUNT, DUST);
    assert!(text(&app, "10"));
}

#[test]
fn new_and_cancelled_drafts_wait_for_a_validation_press() {
    let mut app = start(1.);
    for _ in 0..2 {
        assert!(!text(&app, BAD_ADDRESS));
        fill(&mut app, ADDRESS, "tb1");
        assert!(!text(&app, BAD_ADDRESS));
        open(&mut app, "Review");
        warned(&app, ADDRESS, BAD_ADDRESS);
        open(&mut app, "Cancel draft");
    }
}

fn check_answer(app: &mut App, w: WalletSnapshot, message: &str, edit: bool) {
    assert!(text(app, message));
    let _ = replace_snapshot(app, w);
    assert!(text(app, message));
    if edit {
        fill(app, AMOUNT, "1");
    } else {
        open(app, "Coin control");
        assert!(!text(app, message));
        open(app, "Use coins");
    }
    assert!(!text(app, message));
}

#[test]
fn changed_payment_lasts_until_a_press_or_committed_edit() {
    for edit in [true, false] {
        let mut app = example();
        let mut w = fixtures::normal();
        w.coins.clear();
        let _ = replace_snapshot(&mut app, w.clone());
        check_answer(&mut app, w, CHANGED, edit);
    }
}

pub(super) fn exhausted() -> WalletSnapshot {
    use ofw_app::send::{Draft, Payee, Problem};
    let mut w = fixtures::normal();
    loop {
        let mut draft = Draft::default();
        draft.payees[0] = Payee::new(DEST, "30000");
        match draft.review(&mut w.issuance, &w.coins, &[]) {
            Ok(_) => {}
            Err(Problem::Exhausted) => return w,
            Err(_) => panic!("expected to exhaust the change addresses"),
        }
    }
}

#[test]
fn exhausted_change_lasts_until_a_press_or_committed_edit() {
    for edit in [true, false] {
        let w = exhausted();
        let mut app = wallet(w.clone());
        for name in ["Send", "Fill example", "Review"] {
            open(&mut app, name);
        }
        check_answer(&mut app, w, EXHAUSTED, edit);
    }
}

#[test]
fn a_new_address_uses_the_present_wallet_link() {
    let mut app = start(1.);
    let w = fixtures::normal();
    let mut issued = w.issuance.addresses();
    let first = issued.next().unwrap().address;
    let second = issued.next().unwrap().address;
    fill(&mut app, ADDRESS, first);
    open(&mut app, "Review");
    assert!(present(&app, "Use a new address"));
    let link = format!("bitcoin:{second}?amount=0.00005");
    set_field(&mut app, ADDRESS, &link);
    assert!(present(&app, "Use a new address"));
    open(&mut app, "Use a new address");
    assert!(text(&app, "5000"));
    assert!(!text(&app, &link));
    set_field(&mut app, ADDRESS, first);
    open(&mut app, "Review");
    assert!(present(&app, "Use a new address"));
    set_field(&mut app, ADDRESS, DEST);
    assert!(!present(&app, "Use a new address"));
}

#[test]
fn cancelling_a_draft_with_a_mark_resets_both_warnings() {
    let mut app = start(1.);
    fill(&mut app, ADDRESS, "bad");
    open(&mut app, "Review");
    super::composition::mark(&mut app, AMOUNT);
    open(&mut app, "Review");
    assert!(text(&app, "Finish editing the field first."));
    open(&mut app, "Cancel draft");
    assert!(!text(&app, "Finish editing the field first."));
    assert!(!text(&app, BAD_ADDRESS));
    assert!(node(&app, Role::TextField, ADDRESS)
        .text
        .unwrap()
        .value
        .is_empty());
    fill(&mut app, ADDRESS, "tb");
    assert!(!text(&app, BAD_ADDRESS));
}

#[test]
fn a_temporary_mark_does_not_dismiss_a_changed_payment() {
    let mut app = example();
    let mut w = fixtures::normal();
    w.coins.clear();
    let _ = replace_snapshot(&mut app, w);
    super::composition::mark(&mut app, AMOUNT);
    assert!(text(&app, CHANGED));
    super::composition::cancel(&mut app);
    assert!(text(&app, CHANGED));
    set_field(&mut app, AMOUNT, "30000");
    assert!(text(&app, CHANGED));
    set_field(&mut app, AMOUNT, "5000");
    assert!(!text(&app, CHANGED));
}

#[test]
fn a_second_mark_can_move_finish_to_the_first_field_without_a_press() {
    let mut app = start(1.);
    let finish = "Finish editing the field first.";
    super::composition::mark(&mut app, AMOUNT);
    open(&mut app, "Review");
    warned(&app, AMOUNT, finish);
    super::composition::mark(&mut app, ADDRESS);
    warned(&app, ADDRESS, finish);
    let amount = node(&app, Role::TextField, AMOUNT);
    assert!(amount.relations.described_by.is_empty());
    assert!(!amount.states.contains(States::INVALID));
    super::composition::cancel(&mut app);
    warned(&app, AMOUNT, finish);
    assert_eq!(app.focus(), Some(node(&app, Role::TextField, ADDRESS).id));
}

#[test]
fn a_wallet_refresh_away_from_send_keeps_the_drafts_validation_state() {
    let mut app = start(1.);
    fill(&mut app, ADDRESS, "bad");
    open(&mut app, "Review");
    warned(&app, ADDRESS, BAD_ADDRESS);
    open(&mut app, "Transactions");
    let _ = replace_snapshot(&mut app, fixtures::normal());
    open(&mut app, "Send");
    warned(&app, ADDRESS, BAD_ADDRESS);
}

#[test]
fn finish_names_the_first_marked_field_in_page_order() {
    let mut app = start(1.);
    open(&mut app, "Add recipient");
    super::composition::mark(&mut app, "Address 2");
    super::composition::mark(&mut app, AMOUNT);
    open(&mut app, "Review");
    warned(&app, AMOUNT, "Finish editing the field first.");
    let amount = node(&app, Role::TextField, AMOUNT).id;
    assert_eq!(app.focus(), Some(amount));
}
