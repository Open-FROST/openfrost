use super::*;

const AMOUNT: &str = "Amount 1 in sats";
const TOO_LONG: usize = 70_000;

fn queued_review() -> App {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    fill(&mut app, "Address 1", "");
    app.handle(Event::ImePreedit {
        text: "x".into(),
        caret: 1,
    });
    open(&mut app, "Review");
    assert!(text(&app, "Finish editing the field first."));
    app
}

#[test]
fn refusal_keeps_another_fields_edit_and_selection() {
    let mut app = queued_review();
    let amount = node(&app, Role::TextField, AMOUNT).id;
    let value = Some(A11yValue::Text("5000".into()));
    assert_eq!(
        app.perform_a11y(amount, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
    act(&mut app, amount, A11yAction::SetSelection(1, 3));
    app.handle(Event::ImeCommit("a".repeat(TOO_LONG)));
    check(&app);
    let after = node(&app, Role::TextField, AMOUNT).text.unwrap();
    assert_eq!(after.value, "5000");
    assert_eq!(after.selection, (1, 3));
    let addr = node(&app, Role::TextField, "Address 1");
    assert_eq!(addr.description.as_deref(), Some("Text too long."));
    assert_eq!(addr.text.unwrap().value, DEST);
    assert!(!present(&app, "Choose signers"));
}

#[cfg(target_os = "macos")]
#[test]
fn explicit_mark_update_waits_for_commit() {
    use ofw_mac::text_input::{drive_insert_text, drive_set_marked_text, ImeState, Utf16Range};
    let mut app = start(1.);
    open(&mut app, "Fill example");
    fill(&mut app, "Address 1", "");
    let mut ime = ImeState::new();
    let caret = Utf16Range::new(1, 0);
    let none = Utf16Range::NOT_FOUND;
    drive_set_marked_text(&mut app, &mut ime, "x".into(), caret, none);
    open(&mut app, "Review");
    let range = Utf16Range::new(DEST.len(), 1);
    drive_set_marked_text(&mut app, &mut ime, "y".into(), caret, range);
    assert!(text(&app, "Finish editing the field first."));
    assert!(text(&app, &format!("{DEST}y")));
    assert!(!present(&app, "Choose signers"));
    drive_insert_text(&mut app, &mut ime, String::new(), range);
    assert!(present(&app, "Choose signers"));
}

#[test]
fn a_different_edit_is_not_an_ime_commit() {
    let mut app = queued_review();
    let id = node(&app, Role::TextField, "Address 1").id;
    act(&mut app, id, A11yAction::SetCaret(1));
    assert!(!text(&app, "Enter a valid signet address or link."));
    assert!(!node(&app, Role::TextField, "Address 1")
        .states
        .contains(States::INVALID));
    assert!(text(&app, &format!("{DEST}x")));
}

#[test]
fn adding_a_recipient_keeps_the_first_fields_refusal() {
    let mut app = start(1.);
    fill(&mut app, "Address 1", &"x".repeat(TOO_LONG));
    open(&mut app, "Add recipient");
    let field = node(&app, Role::TextField, "Address 1");
    assert_eq!(field.description.as_deref(), Some("Text too long."));
    assert!(field.states.contains(States::INVALID));
}

#[test]
fn refusal_does_not_restore_a_warning_for_a_corrected_address() {
    let mut app = start(1.);
    let wallet = fixtures::normal();
    let old = wallet.issuance.open_requests().next().unwrap().address;
    fill(&mut app, "Address 1", old);
    fill(&mut app, AMOUNT, "5000");
    open(&mut app, "Review");
    assert!(present(&app, "Use a new address"));
    fill(&mut app, AMOUNT, "");
    app.handle(Event::ImePreedit {
        text: "0".into(),
        caret: 1,
    });
    open(&mut app, "Review");
    let address = node(&app, Role::TextField, "Address 1").id;
    let value = Some(A11yValue::Text(DEST.into()));
    assert_eq!(
        app.perform_a11y(address, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
    app.handle(Event::ImeCommit("a".repeat(TOO_LONG)));
    check(&app);
    let corrected = node(&app, Role::TextField, "Address 1");
    assert_eq!(corrected.text.unwrap().value, DEST);
    assert!(!corrected.states.contains(States::INVALID));
    assert!(!present(&app, "Use a new address"));
}

fn cancel_after_link_edit(link: &str) -> App {
    let mut app = start(1.);
    fill(
        &mut app,
        "Address 1",
        &format!("bitcoin:{DEST}?amount=0.0001"),
    );
    fill(&mut app, AMOUNT, "5000");
    open(&mut app, "Review");
    let warning = "Check the amount and payment link.";
    assert!(text(&app, warning));
    fill(&mut app, "Fee rate", "");
    app.handle(Event::ImePreedit {
        text: "0".into(),
        caret: 1,
    });
    open(&mut app, "Review");
    let id = node(&app, Role::TextField, "Address 1").id;
    let value = Some(A11yValue::Text(link.into()));
    assert_eq!(
        app.perform_a11y(id, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
    app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    check(&app);
    app
}

#[test]
fn cancellation_rechecks_the_link_behind_an_amount_warning() {
    let warning = "Check the amount and payment link.";
    let still_wrong = cancel_after_link_edit(&format!("bitcoin:{DEST}?amount=0.0002"));
    assert!(text(&still_wrong, warning));
    let app = cancel_after_link_edit(DEST);
    assert!(!text(&app, warning));
    assert!(!node(&app, Role::TextField, AMOUNT)
        .states
        .contains(States::INVALID));
    assert!(!present(&app, "Choose signers"));
}

fn set_field(app: &mut App, name: &str, value: &str) {
    let id = node(app, Role::TextField, name).id;
    let value = Some(A11yValue::Text(value.into()));
    assert_eq!(
        app.perform_a11y(id, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
}

fn mark(app: &mut App, name: &str) {
    let id = node(app, Role::TextField, name).id;
    act(app, id, A11yAction::Focus);
    app.handle(Event::ImePreedit {
        text: "0".into(),
        caret: 1,
    });
}

fn cancel(app: &mut App) {
    app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    check(app);
}

#[test]
fn cancellation_does_not_revive_a_shortfall_after_an_edit() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    set_field(&mut app, AMOUNT, "40000000");
    open(&mut app, "Review");
    let warning = "Not enough funds including the fee.";
    assert!(text(&app, warning));
    mark(&mut app, "Fee rate");
    open(&mut app, "Review");
    set_field(&mut app, AMOUNT, "30000");
    cancel(&mut app);
    assert!(!text(&app, warning));
    assert!(!present(&app, "Choose signers"));
}

#[test]
fn a_different_error_retires_the_dust_warning() {
    for amount in ["abc", ""] {
        let mut app = start(1.);
        fill(&mut app, "Address 1", DEST);
        fill(&mut app, AMOUNT, "1");
        open(&mut app, "Review");
        let warning = "Amount below the dust limit.";
        assert!(text(&app, warning));
        set_field(&mut app, AMOUNT, amount);
        assert!(!text(&app, warning));
        assert!(!node(&app, Role::TextField, AMOUNT)
            .states
            .contains(States::INVALID));
    }
}

#[test]
fn an_incomplete_address_cannot_restore_a_link_conflict() {
    for link in ["", "bitcoin:tb1"] {
        let app = cancel_after_link_edit(link);
        assert!(!text(&app, "Check the amount and payment link."));
        assert!(!node(&app, Role::TextField, AMOUNT)
            .states
            .contains(States::INVALID));
    }
}

#[test]
fn waiting_on_two_fields_keeps_the_original_warning() {
    let mut app = start(1.);
    let w = fixtures::normal();
    let own = w.issuance.open_requests().next().unwrap().address;
    fill(&mut app, "Address 1", own);
    fill(&mut app, AMOUNT, "5000");
    open(&mut app, "Review");
    assert!(present(&app, "Use a new address"));
    mark(&mut app, AMOUNT);
    mark(&mut app, "Address 1");
    open(&mut app, "Review");
    app.handle(Event::ImeCommit(String::new()));
    assert_eq!(app.focus(), Some(node(&app, Role::TextField, AMOUNT).id));
    cancel(&mut app);
    assert!(!text(&app, "Finish editing the field first."));
    assert!(text(&app, "This wallet address is unavailable."));
    assert!(present(&app, "Use a new address"));
}

#[test]
fn incoming_funds_retire_a_hidden_shortfall() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    set_field(&mut app, AMOUNT, "40000000");
    open(&mut app, "Review");
    let warning = "Not enough funds including the fee.";
    assert!(text(&app, warning));
    mark(&mut app, "Fee rate");
    open(&mut app, "Review");
    let mut w = fixtures::normal();
    w.coins[1].amount += 50000000;
    w.balance.confirmed += 50000000;
    let _ = ofw_app::replace_snapshot(&mut app, w);
    cancel(&mut app);
    assert!(!text(&app, warning));
}

#[test]
fn cancelling_the_second_mark_cancels_review_immediately() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    mark(&mut app, AMOUNT);
    mark(&mut app, "Address 1");
    open(&mut app, "Review");
    let amount = node(&app, Role::TextField, AMOUNT).id;
    let _ = app.cancel_composition(amount);
    let address = node(&app, Role::TextField, "Address 1").id;
    act(&mut app, address, A11yAction::Focus);
    app.handle(Event::ImeCommit(String::new()));
    assert!(!present(&app, "Choose signers"));
    assert!(!text(&app, "Finish editing the field first."));
    open(&mut app, "Review");
    assert!(present(&app, "Choose signers"));
}

#[test]
fn committing_every_mark_resumes_review_in_either_order() {
    for order in [[AMOUNT, "Address 1"], ["Address 1", AMOUNT]] {
        let mut app = start(1.);
        open(&mut app, "Fill example");
        mark(&mut app, AMOUNT);
        mark(&mut app, "Address 1");
        open(&mut app, "Review");
        for name in order {
            let id = node(&app, Role::TextField, name).id;
            act(&mut app, id, A11yAction::Focus);
            app.handle(Event::ImeCommit(String::new()));
        }
        assert!(present(&app, "Choose signers"));
    }
}
