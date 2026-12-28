use super::composition::{cancel, mark, set_field};
use super::*;

const AMOUNT: &str = "Amount 1 in sats";
const ADDRESS: &str = "Address 1";

fn begin_mark(app: &mut App, name: &str) {
    fill(app, name, "");
    app.handle(Event::ImePreedit {
        text: "0".into(),
        caret: 1,
    });
}

#[test]
fn cancelling_a_mark_keeps_the_new_focus() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    begin_mark(&mut app, ADDRESS);
    open(&mut app, "Review");
    let address = node(&app, Role::TextField, ADDRESS).id;
    let amount = node(&app, Role::TextField, AMOUNT).id;
    act(&mut app, amount, A11yAction::Focus);
    let _ = app.cancel_composition(address);
    assert_eq!(app.focus(), Some(amount));
    app.handle(Event::Text("7".into()));
    assert!(text(&app, "300007"));
    assert!(text(&app, DEST));
}

#[test]
fn restoring_an_address_warning_keeps_focus_on_the_refused_amount() {
    let mut app = start(1.);
    fill(&mut app, ADDRESS, "bad");
    open(&mut app, "Review");
    begin_mark(&mut app, AMOUNT);
    open(&mut app, "Review");
    let amount = node(&app, Role::TextField, AMOUNT).id;
    app.handle(Event::ImeCommit("x".repeat(70_000)));
    assert_eq!(app.focus(), Some(amount));
    let address = node(&app, Role::TextField, ADDRESS);
    assert!(address.states.contains(States::INVALID));
    assert!(!address.relations.described_by.is_empty());
    assert!(text(&app, "Enter a valid signet address or link."));
    check(&app);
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
fn an_invalid_amount_replaces_the_dust_warning() {
    for amount in ["abc", ""] {
        let mut app = start(1.);
        fill(&mut app, "Address 1", DEST);
        fill(&mut app, AMOUNT, "1");
        open(&mut app, "Review");
        let warning = "Amount below the dust limit.";
        assert!(text(&app, warning));
        set_field(&mut app, AMOUNT, amount);
        assert!(!text(&app, warning));
        assert!(text(&app, "Check the amount and payment link."));
        assert!(node(&app, Role::TextField, AMOUNT)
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
fn cancelling_a_mark_keeps_focus_on_add_recipient() {
    let mut app = start(1.);
    begin_mark(&mut app, ADDRESS);
    open(&mut app, "Review");
    assert!(text(&app, "Finish editing the field first."));
    let address = node(&app, Role::TextField, ADDRESS).id;
    let add = node(&app, Role::Button, "Add recipient").id;
    act(&mut app, add, A11yAction::Focus);
    let _ = app.cancel_composition(address);
    assert!(!text(&app, "Finish editing the field first."));
    assert_eq!(app.focus(), Some(add));
    assert_eq!(node(&app, Role::Button, "Add recipient").id, add);
}

#[test]
fn details_keeps_the_toggle_and_restores_the_label_warning() {
    let mut app = example();
    let warning = "Enter a label (1 to 80 characters).";
    open(&mut app, "Choose signers");
    assert!(text(&app, warning));
    let toggle = node(&app, Role::Button, "Payment details").id;
    act(&mut app, toggle, A11yAction::Focus);
    open(&mut app, "Payment details");
    assert!(!text(&app, warning));
    assert_eq!(node(&app, Role::Button, "Back to review").id, toggle);
    assert_eq!(app.focus(), Some(toggle));
    open(&mut app, "Back to review");
    assert!(text(&app, warning));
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
    mark(&mut app, "Fee rate");
    open(&mut app, "Review");
    set_field(&mut app, ADDRESS, link);
    cancel(&mut app);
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

#[test]
fn coin_control_keeps_its_commands_and_unrelated_rows_when_picks_change() {
    let mut app = start(1.);
    open(&mut app, "Coin control");
    let button = |app: &App, name| node(app, Role::Button, name).id;
    let automatic = button(&app, "Automatic");
    let done = button(&app, "Use coins");
    let other = button(&app, "Pick 4");
    open(&mut app, "Pick 2");
    assert_eq!(button(&app, "Automatic"), automatic);
    assert_eq!(button(&app, "Use coins"), done);
    assert_eq!(button(&app, "Pick 4"), other);
    open(&mut app, "Use coins");
    app.release_destroyed_a11y(&[automatic, done]);
    open(&mut app, "Coin control");
    assert_eq!(button(&app, "Automatic"), automatic);
    assert_eq!(button(&app, "Use coins"), done);
}

#[test]
fn returning_from_details_keeps_focus_on_the_toggle_while_signing() {
    let mut app = prepared();
    let id = node(&app, Role::Button, "Payment details").id;
    act(&mut app, id, A11yAction::Focus);
    open(&mut app, "Payment details");
    assert_eq!(app.focus(), Some(id));
    open(&mut app, "Back to review");
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn review_keeps_its_live_id_when_the_bridge_still_holds_the_previous_page() {
    let mut app = start(1.);
    open(&mut app, "Coin control");
    open(&mut app, "Use coins");
    let id = node(&app, Role::Button, "Review").id;
    open(&mut app, "Review");
    assert_eq!(node(&app, Role::Button, "Review").id, id);
    super::composition::set_field(&mut app, ADDRESS, DEST);
    assert_eq!(node(&app, Role::Button, "Review").id, id);
}

#[test]
fn refusal_keeps_another_fields_edit_and_selection() {
    let mut app = super::composition::refused_review();
    let amount = node(&app, Role::TextField, AMOUNT).id;
    let value = Some(A11yValue::Text("5000".into()));
    assert_eq!(
        app.perform_a11y(amount, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
    act(&mut app, amount, A11yAction::SetSelection(1, 3));
    app.handle(Event::ImeCommit("a".repeat(70_000)));
    check(&app);
    let after = node(&app, Role::TextField, AMOUNT).text.unwrap();
    assert_eq!(after.value, "5000");
    assert_eq!(after.selection, (1, 3));
    let addr = node(&app, Role::TextField, "Address 1");
    assert_eq!(addr.description.as_deref(), Some("Text too long."));
    assert_eq!(addr.text.unwrap().value, DEST);
    assert!(!present(&app, "Choose signers"));
}

#[test]
fn a_press_after_coin_control_keeps_focus_on_the_pressed_button() {
    let mut app = start(1.);
    open(&mut app, "Coin control");
    // The bridge has not yet released the elements of the first form.
    open(&mut app, "Use coins");
    let id = node(&app, Role::Button, "Send max").id;
    act(&mut app, id, A11yAction::Focus);
    press(&mut app, Key::Space);
    assert!(text(&app, "max"));
    assert_eq!(node(&app, Role::Button, "Send max").id, id);
    assert_eq!(app.focus(), Some(id));
}
