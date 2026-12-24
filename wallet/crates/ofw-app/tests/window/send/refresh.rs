use super::*;
use ofw_app::{mark_paid, replace_snapshot, NetworkKind, SignerState};

#[test]
fn same_wallet_refresh_preserves_preedit_and_caret() {
    let mut app = start(2.);
    fill(&mut app, "Address 1", "AC");
    press(&mut app, Key::Left);
    app.handle(Event::ImePreedit {
        text: "B".into(),
        caret: 1,
    });
    let before = node(&app, Role::TextField, "Address 1");
    let mut w = fixtures::normal();
    w.sync.height += 1;
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    let now = node(&app, Role::TextField, "Address 1");
    assert_eq!(app.focus(), Some(before.id));
    assert_eq!(now.id, before.id);
    assert!(now.text == before.text);
    app.handle(Event::ImeCommit("B".into()));
    assert!(text(&app, "ABC"));
}

#[test]
fn presence_keeps_progress_but_changed_signer_identity_drops_authorization() {
    let mut app = prepared();
    open(&mut app, "Sign as 1");
    press(&mut app, Key::Tab);
    let last = node(&app, Role::Button, "Sign as 3").id;
    let mut w = fixtures::normal();
    w.signers.reverse();
    w.signers[0].state = SignerState::Ready;
    let _ = replace_snapshot(&mut app, w.clone());
    assert_eq!(app.focus(), Some(last));
    assert!(text(&app, "Signed"));
    w.signers[0].name = "Changed".into();
    let _ = replace_snapshot(&mut app, w);
    assert!(!present(&app, "Sign as 3"));
    assert_ne!(
        app.perform_a11y(last, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert!(present(&app, "Review"));
    check(&app);
}

#[test]
fn removing_funding_invalidates_ready_without_stealing_status_focus() {
    let mut app = prepared();
    open(&mut app, "Sign as 1");
    open(&mut app, "Sign as 3");
    let broadcast = node(&app, Role::Button, "Broadcast").id;
    press(&mut app, Key::F6);
    let status = node(&app, Role::StatusBar, "Wallet status").id;
    assert_eq!(app.focus(), Some(status));
    let mut w = fixtures::normal();
    w.coins.clear();
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(status));
    assert!(present(&app, "Review"));
    assert_ne!(
        app.perform_a11y(broadcast, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    check(&app);
}

#[test]
fn payment_to_a_reserved_recipient_invalidates_the_review() {
    let mut app = start(1.);
    let w = fixtures::normal();
    let next = w.issuance.highest_issued(Chain::Receive).unwrap() + 1;
    fill(
        &mut app,
        "Address 1",
        w.issuance.open_requests().next().unwrap().address,
    );
    fill(&mut app, "Amount 1 in sats", "5000");
    for name in ["Review", "Use a new address", "Review"] {
        open(&mut app, name);
    }
    let id = node(&app, Role::Button, "Choose signers").id;
    let _ = mark_paid(&mut app, 5);
    assert_eq!(node(&app, Role::Button, "Choose signers").id, id);
    let _ = mark_paid(&mut app, next);
    assert!(!present(&app, "Choose signers"));
    open(&mut app, "Review");
    assert!(present(&app, "Use a new address"));
}

#[test]
fn real_network_never_offers_simulated_payments() {
    let mut w = fixtures::normal();
    w.network = NetworkKind::Mainnet;
    let mut app = wallet(w);
    open(&mut app, "Send");
    assert!(!present(&app, "Review"));
    assert!(!present(&app, "Fill example"));
}

#[test]
fn saved_drafts_preserve_labels_and_switching_keeps_the_current_payment() {
    let mut app = example();
    fill(&mut app, "Transaction label", "Saved");
    open(&mut app, "Save draft");
    fill(&mut app, "Address 1", "Incomplete");
    open(&mut app, "Resume draft 1");
    open(&mut app, "Review");
    assert!(text(&app, "Saved"));
    open(&mut app, "Cancel draft");
    open(&mut app, "Resume draft 1");
    assert!(text(&app, "Incomplete"));
}

#[test]
fn a_paid_destination_warns_on_the_next_independent_send() {
    let mut app = prepared();
    for name in [
        "Sign as 1",
        "Sign as 3",
        "Broadcast",
        "New payment",
        "Fill example",
        "Review",
    ] {
        open(&mut app, name);
    }
    assert!(text(&app, "Recipient address reused"));
    open(&mut app, "Continue");
    assert!(present(&app, "Transaction label"));
}

#[test]
fn retaining_a_payment_reader_keeps_header_and_status_actions_connected() {
    let mut app = example();
    open(&mut app, "Payment details");
    open(&mut app, "Address 1");
    let before = app.focus();
    let _ = replace_snapshot(&mut app, fixtures::normal());
    assert_eq!(app.focus(), before);
    open(&mut app, "Done");
    open(&mut app, "Name");
    node(&app, Role::Dialog, "Wallet name");
}

#[test]
fn fields_never_submit_a_truncated_payment_link() {
    let mut app = start(2.);
    use ofw_wallet::{Bip21Uri, WalletNetwork, MAX_BIP21_LEN};
    let mut prefix = format!("bitcoin:{DEST}?amount=0.001&message=");
    prefix.push_str(&"x".repeat(MAX_BIP21_LEN - prefix.len()));
    assert_eq!(prefix.len(), MAX_BIP21_LEN);
    assert!(Bip21Uri::parse(&prefix, WalletNetwork::Signet).is_ok());
    let uri = format!("{prefix}&req-unknown=1");
    assert!(uri.len() > ofw_wallet::MAX_BIP21_LEN);
    fill(&mut app, "Address 1", &uri);
    assert!(
        node(&app, Role::TextField, "Address 1")
            .text
            .unwrap()
            .value
            .len()
            > MAX_BIP21_LEN
    );
    open(&mut app, "Review");
    assert!(!present(&app, "Choose signers"));
    assert!(node(&app, Role::TextField, "Address 1")
        .states
        .contains(States::INVALID));
}

#[test]
fn corrected_label_clears_the_error_before_the_next_command() {
    let mut app = example();
    open(&mut app, "Choose signers");
    fill(&mut app, "Transaction label", "Lunch");
    let label = node(&app, Role::TextField, "Transaction label");
    assert!(!label.states.contains(States::INVALID));
    assert!(label.relations.described_by.is_empty());
}

#[test]
fn a_picked_coin_that_refreezes_cannot_silently_drop_out_of_send_max() {
    let mut app = start(1.);
    for action in [
        "Fill example",
        "Send max",
        "Coin control",
        "Pick 2",
        "Pick 4",
        "Use coins",
    ] {
        open(&mut app, action);
    }
    let mut w = fixtures::normal();
    w.coins[1].frozen = true;
    let _ = replace_snapshot(&mut app, w);
    open(&mut app, "Review");
    assert!(text(&app, "Unfreeze the selected coins first."));
    open(&mut app, "Coin control");
    assert!(text(&app, "Selected coin is frozen."));
    open(&mut app, "Unfreeze 2");
    assert!(present(&app, "Remove 2"));
    assert!(!text(&app, "Selected coin is frozen."));
    open(&mut app, "Use coins");
    assert!(text(&app, "2 picked"));
    open(&mut app, "Review");
    assert!(present(&app, "Review payment"));
}

#[test]
fn recipient_controls_follow_their_output_when_adding_and_removing() {
    let mut app = start(2.);
    let first = node(&app, Role::TextField, "Address 1").id;
    open(&mut app, "Add recipient");
    assert_eq!(node(&app, Role::TextField, "Address 1").id, first);
    let second = node(&app, Role::TextField, "Address 2").id;
    assert_eq!(app.focus(), Some(second));
    fill(&mut app, "Address 2", DEST);
    open(&mut app, "Remove 1");
    let kept = node(&app, Role::TextField, "Address 1");
    assert_eq!(kept.id, second);
    assert!(app.a11y_snapshot().node(first).is_none());
    assert_eq!(kept.text.unwrap().value, DEST);
}

#[test]
fn all_digits_of_the_largest_valid_entry_fit_at_double_text() {
    let mut app = start(2.);
    fill(&mut app, "Amount 1 in sats", "2100000000000000");
    let amount = node(&app, Role::TextField, "Amount 1 in sats");
    let digits = amount.text.unwrap().char_bounds;
    assert_eq!(digits.len(), 16);
    assert!(digits
        .iter()
        .all(|r| !r.is_empty() && r.x >= amount.bounds.x && r.right() <= amount.bounds.right()));
}

#[test]
fn the_choice_group_and_remaining_action_follow_the_slot() {
    let mut app = example();
    fill(&mut app, "Transaction label", "Rent");
    open(&mut app, "Choose signers");
    let slot = node(&app, Role::CheckBox, "Select Signer 1")
        .parent
        .unwrap();
    choose(&mut app, 1);
    assert_eq!(
        node(&app, Role::CheckBox, "Select Signer 1").parent,
        Some(slot)
    );
    choose(&mut app, 3);
    open(&mut app, "Start demo");
    let last = node(&app, Role::Button, "Sign as 3").id;
    open(&mut app, "Sign as 1");
    assert_eq!(node(&app, Role::Button, "Sign as 3").id, last);
    let status = node(&app, Role::Text, "Signed by 1");
    assert_eq!(status.parent, Some(slot));
    assert_eq!(app.focus(), Some(status.id));
}

#[test]
fn resuming_a_draft_keeps_an_input_label_typed_without_any_other_entry() {
    let mut app = example();
    open(&mut app, "Save draft");
    for name in ["Fill example", "Send max", "Review", "Continue"] {
        open(&mut app, name);
    }
    let snap = app.a11y_snapshot();
    let mut names = snap.nodes.iter().map(|n| n.name.to_string());
    let input = names
        .find(|n| n.starts_with("Input ") && n.ends_with(" label"))
        .unwrap();
    fill(&mut app, &input, "Old coin");
    open(&mut app, "Edit payment");
    super::composition::set_field(&mut app, "Address 1", "");
    super::composition::set_field(&mut app, "Amount 1 in sats", "");
    open(&mut app, "Resume draft 1");
    open(&mut app, "Resume draft 1");
    for name in ["Fill example", "Send max", "Review", "Continue"] {
        open(&mut app, name);
    }
    assert!(text(&app, "Old coin"));
}
