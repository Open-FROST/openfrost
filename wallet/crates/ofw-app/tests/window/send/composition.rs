use super::*;

const AMOUNT: &str = "Amount 1 in sats";
const TOO_LONG: usize = 70_000;

fn refused_review() -> App {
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
    let mut app = refused_review();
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
#[ignore = "Pending Send validation"]
fn explicit_mark_update_and_commit_need_a_new_press() {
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
    assert!(!present(&app, "Choose signers"));
    open(&mut app, "Review");
    assert!(present(&app, "Choose signers"));
}

#[test]
fn a_different_edit_is_not_an_ime_commit() {
    let mut app = refused_review();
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
    set_field(&mut app, "Address 1", DEST);
    app.handle(Event::ImeCommit("a".repeat(TOO_LONG)));
    check(&app);
    let corrected = node(&app, Role::TextField, "Address 1");
    assert_eq!(corrected.text.unwrap().value, DEST);
    assert!(!corrected.states.contains(States::INVALID));
    assert!(!present(&app, "Use a new address"));
}

pub(super) fn set_field(app: &mut App, name: &str, value: &str) {
    let id = node(app, Role::TextField, name).id;
    let value = Some(A11yValue::Text(value.into()));
    assert_eq!(
        app.perform_a11y(id, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
}

pub(super) fn mark(app: &mut App, name: &str) {
    let id = node(app, Role::TextField, name).id;
    act(app, id, A11yAction::Focus);
    app.handle(Event::ImePreedit {
        text: "0".into(),
        caret: 1,
    });
}

pub(super) fn cancel(app: &mut App) {
    app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    check(app);
}

#[test]
#[ignore = "Pending Send validation"]
fn ending_one_mark_moves_the_hint_without_moving_focus() {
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
    let address = node(&app, Role::TextField, "Address 1").id;
    assert_eq!(app.focus(), Some(address));
    let amount = node(&app, Role::TextField, AMOUNT);
    assert_eq!(amount.relations.described_by.len(), 1);
    let _ = app.cancel_composition(amount.id);
    assert!(!text(&app, "Finish editing the field first."));
    assert!(text(&app, "This wallet address is unavailable."));
    assert!(present(&app, "Use a new address"));
}

#[test]
#[ignore = "Pending Send validation"]
fn cancelling_one_mark_keeps_the_hint_until_the_other_ends() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    mark(&mut app, AMOUNT);
    mark(&mut app, "Address 1");
    open(&mut app, "Review");
    let amount = node(&app, Role::TextField, AMOUNT).id;
    let _ = app.cancel_composition(amount);
    assert!(text(&app, "Finish editing the field first."));
    let address = node(&app, Role::TextField, "Address 1").id;
    act(&mut app, address, A11yAction::Focus);
    app.handle(Event::ImeCommit(String::new()));
    assert!(!present(&app, "Choose signers"));
    assert!(!text(&app, "Finish editing the field first."));
    open(&mut app, "Review");
    assert!(present(&app, "Choose signers"));
}

#[test]
#[ignore = "Pending Send validation"]
fn committing_every_mark_in_either_order_needs_a_new_press() {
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
        assert!(!present(&app, "Choose signers"));
        open(&mut app, "Review");
        assert!(present(&app, "Choose signers"));
    }
}

fn marked_amount() -> App {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    let id = node(&app, Role::TextField, AMOUNT).id;
    act(&mut app, id, A11yAction::Focus);
    app.handle(Event::ImePreeditRange {
        range: Some((0, 5)),
        text: "30000".into(),
        selection: (0, 5),
    });
    open(&mut app, "Review");
    assert!(text(&app, "Finish editing the field first."));
    still_composing_payment(&app, "30000");
    app
}

fn still_composing_payment(app: &App, amount: &str) {
    check(app);
    assert!(present(app, "Review"));
    assert!(!present(app, "Transaction diagram"));
    assert_eq!(
        node(app, Role::TextField, AMOUNT).text.unwrap().value,
        amount
    );
    assert!(!app.a11y_snapshot().nodes.iter().any(|n| {
        n.value == Some(ofw_ui::sats_a11y_value(Some(30_000))) || n.name.contains("30,000")
    }));
}

fn review_shown_amount(app: &mut App) {
    let value = node(app, Role::TextField, AMOUNT).text.unwrap().value;
    open(app, "Review");
    assert!(present(app, "Transaction diagram"));
    open(app, "Payment details");
    assert_eq!(
        node(app, Role::Text, "Recipient 1 amount").value,
        Some(ofw_ui::sats_a11y_value(Some(value.parse().unwrap())))
    );
}

#[test]
#[ignore = "Pending Send validation"]
fn unmark_then_paste_needs_a_new_review_press() {
    let mut app = marked_amount();
    app.handle(Event::ImeUnmark);
    still_composing_payment(&app, "30000");
    app.handle(Event::Paste("5000".into()));
    still_composing_payment(&app, "5000");
    review_shown_amount(&mut app);
}

#[test]
#[ignore = "Pending Send validation"]
fn a_commit_needs_a_new_review_press() {
    let mut app = marked_amount();
    app.handle(Event::ImeCommit("5000".into()));
    still_composing_payment(&app, "5000");
    review_shown_amount(&mut app);
}

#[test]
fn cancelling_the_mark_needs_a_new_review_press() {
    let mut app = marked_amount();
    cancel(&mut app);
    still_composing_payment(&app, "30000");
    review_shown_amount(&mut app);
}

#[test]
#[ignore = "Pending Send validation"]
fn two_marks_keep_the_committed_amount_across_layout() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    set_field(&mut app, AMOUNT, "300000");
    still_composing_payment(&app, "300000");
    mark(&mut app, "Address 1");
    still_composing_payment(&app, "300000");
    let id = node(&app, Role::TextField, AMOUNT).id;
    act(&mut app, id, A11yAction::Focus);
    app.handle(Event::ImePreeditRange {
        range: Some((0, 6)),
        text: "300000".into(),
        selection: (6, 6),
    });
    still_composing_payment(&app, "300000");
    open(&mut app, "Review");
    still_composing_payment(&app, "300000");
    let address = node(&app, Role::TextField, "Address 1").id;
    let _ = app.cancel_composition(address);
    still_composing_payment(&app, "300000");
    assert!(text(&app, "Finish editing the field first."));
    act(&mut app, id, A11yAction::Focus);
    app.handle(Event::ImeCommit("300000".into()));
    still_composing_payment(&app, "300000");
    app.resize(MIN_SIZE, 1.);
    still_composing_payment(&app, "300000");
}
