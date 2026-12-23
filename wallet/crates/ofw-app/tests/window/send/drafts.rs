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

fn compose(app: &mut App, name: &str, marked: &str) {
    let id = node(app, Role::TextField, name).id;
    act(app, id, A11yAction::Focus);
    app.handle(Event::ImePreedit {
        text: marked.into(),
        caret: marked.len(),
    });
}
#[test]
fn keep_committed_edits_after_composition_on_leave_and_invalidation() {
    let mut app = start(2.);
    fill(&mut app, "Address 1", DEST);
    fill(&mut app, "Amount 1 in sats", "5000");
    compose(&mut app, "Address 1", "a");
    open(&mut app, COINS);
    open(&mut app, "Send");
    assert!(text(&app, DEST) && text(&app, "5000"));
    let mut app = manual();
    compose(&mut app, "Transaction label", "x");
    let mut w = fixtures::normal();
    w.coins[3].frozen = true;
    let _ = replace_snapshot(&mut app, w);
    assert!(text(&app, "Payment changed. Review it again."));
    visible_error(&app, "Payment changed. Review it again.");
    let _ = replace_snapshot(&mut app, fixtures::normal());
    open(&mut app, "Review");
    assert!(text(&app, "Lunch") && text(&app, "Old"));
}
#[test]
#[ignore = "Pending Send validation"]
fn review_links_the_composition_error_and_needs_a_new_press() {
    let mut app = start(2.);
    fill(&mut app, "Address 1", DEST);
    fill(&mut app, "Amount 1 in sats", "500");
    compose(&mut app, "Amount 1 in sats", "0");
    open(&mut app, "Review");
    let n = node(&app, Role::TextField, "Amount 1 in sats");
    assert!(n.states.contains(States::INVALID));
    assert_eq!(n.relations.described_by.len(), 1);
    assert!(n.text.unwrap().marked_range.is_some());
    assert!(text(&app, "Finish editing the field first."));
    visible_error(&app, "Finish editing the field first.");
    app.handle(Event::ImeCommit("0".into()));
    check(&app);
    assert!(!present(&app, "Choose signers"));
}
#[test]
fn cancelling_a_composition_does_not_add_a_recipient() {
    let mut app = start(2.);
    compose(&mut app, "Address 1", "x");
    open(&mut app, "Add recipient");
    app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    app.handle(Event::Text("y".into()));
    assert!(!present(&app, "Address 2"));
    assert!(!text(&app, "Finish editing the field first."));
}
#[test]
fn invalid_optional_note_blocks_signer_choice_and_save_until_fixed() {
    for button in ["Save draft", "Choose signers"] {
        let mut app = manual();
        let id = node(&app, Role::TextField, "Input 1 label").id;
        let _ = app.perform_a11y(
            id,
            A11yAction::SetText,
            Some(A11yValue::Text("\u{200b}".into())),
        );
        open(&mut app, button);
        let n = node(&app, Role::TextField, "Input 1 label");
        assert_eq!(app.focus(), Some(n.id));
        assert!(n.states.contains(States::INVALID));
        assert_eq!(n.relations.described_by.len(), 1);
        visible_error(&app, "Use 1 to 80 characters or leave blank.");
        let _ = app.perform_a11y(n.id, A11yAction::SetText, Some(A11yValue::Text("".into())));
        open(&mut app, button);
        assert!(!present(&app, "Input 1 label"));
    }
}

pub(super) fn visible_error(app: &App, message: &str) {
    let snap = app.a11y_snapshot();
    let n = snap
        .nodes
        .iter()
        .find(|n| matches!(&n.value,Some(A11yValue::Text(s)) if s==message))
        .unwrap();
    let clip = n.clip.unwrap();
    assert!(
        n.bounds.y >= clip.y && n.bounds.bottom() <= clip.bottom(),
        "{message} {:?} in {clip:?}",
        n.bounds
    );
}

fn refused_payment() -> App {
    let mut app = start(2.);
    let w = fixtures::normal();
    let old = w.issuance.open_requests().next().unwrap().address;
    fill(&mut app, "Address 1", old);
    fill(&mut app, "Amount 1 in sats", "5000");
    open(&mut app, "Review");
    let id = node(&app, Role::TextField, "Address 1").id;
    act(&mut app, id, A11yAction::SetSelection(0, old.len()));
    compose(&mut app, "Address 1", DEST);
    app
}
#[test]
fn fresh_does_not_overwrite_the_composed_destination() {
    let mut app = refused_payment();
    open(&mut app, "Use a new address");
    app.handle(Event::ImeCommit(DEST.into()));
    assert!(text(&app, DEST));
    assert!(!present(&app, "Use a new address"));
}
#[test]
fn cancellation_restores_the_existing_refusal_and_its_action() {
    let mut app = refused_payment();
    open(&mut app, "Review");
    app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    assert!(text(&app, "This wallet address is unavailable."));
    open(&mut app, "Use a new address");
    assert!(!present(&app, "Use a new address"));
}
#[test]
#[ignore = "Pending Send validation"]
fn committing_identical_text_needs_a_new_review_press() {
    let mut app = start(2.);
    fill(&mut app, "Address 1", DEST);
    fill(&mut app, "Amount 1 in sats", "5000");
    let id = node(&app, Role::TextField, "Amount 1 in sats").id;
    act(&mut app, id, A11yAction::SetSelection(0, 4));
    compose(&mut app, "Amount 1 in sats", "5000");
    open(&mut app, "Review");
    app.handle(Event::ImeCommit("5000".into()));
    assert!(!present(&app, "Choose signers"));
}

#[test]
fn validator_cancellation_restores_warning_and_recovery() {
    let mut app = refused_payment();
    open(&mut app, "Review");
    let prior = node(&app, Role::TextField, "Address 1");
    const OVERSIZED: usize = 70_000;
    let effects = app.handle(Event::ImeCommit("x".repeat(OVERSIZED)));
    assert!(text(&app, "This wallet address is unavailable."));
    let field = node(&app, Role::TextField, "Address 1");
    assert_eq!(field.id, prior.id);
    assert_eq!(field.description.as_deref(), Some("Text too long."));
    assert!(effects
        .iter()
        .any(|e| matches!(e, ofw_ui::AppEffect::Announce(a) if a.text == "Text too long.")));
    open(&mut app, "Use a new address");
    assert!(!present(&app, "Use a new address"));
}

#[test]
#[ignore = "Pending Send validation"]
fn identical_replacement_needs_a_new_review_press() {
    let mut app = start(2.);
    open(&mut app, "Fill example");
    let id = node(&app, Role::TextField, "Address 1").id;
    act(&mut app, id, A11yAction::SetSelection(0, DEST.len()));
    compose(&mut app, "Address 1", DEST);
    open(&mut app, "Review");
    app.handle(Event::ImeReplace {
        range: (0, DEST.len()),
        text: DEST.into(),
    });
    assert!(!present(&app, "Choose signers"));
}
