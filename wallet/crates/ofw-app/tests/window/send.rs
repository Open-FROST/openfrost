use super::*;
use ofw_app::{Chain, MIN_SIZE};
use ofw_ui::Theme;

const DEST: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
const NOTICE: &str = "Demo: no signer was asked";

fn start(scale: f32) -> App {
    let mut app = wallet(fixtures::normal());
    app.set_theme(Theme::light().with_text_scale(scale));
    app.resize(MIN_SIZE, 1.);
    open(&mut app, "Send");
    app
}
fn fill(app: &mut App, name: &str, value: &str) {
    let id = node(app, Role::TextField, name).id;
    act(app, id, A11yAction::Focus);
    app.handle(Event::Text(value.into()));
    check(app);
}
fn present(app: &App, name: &str) -> bool {
    app.a11y_snapshot().nodes.iter().any(|n| n.name == name)
}
fn choose(app: &mut App, slot: u16) {
    let id = node(app, Role::CheckBox, &format!("Select Signer {slot}")).id;
    act(app, id, A11yAction::Toggle);
    assert!(app
        .a11y_snapshot()
        .node(id)
        .unwrap()
        .states
        .contains(States::CHECKED));
}
fn example() -> App {
    let mut app = start(2.);
    open(&mut app, "Fill example");
    open(&mut app, "Review");
    node(&app, Role::Group, "Transaction diagram");
    app
}
fn prepared() -> App {
    let mut app = example();
    fill(&mut app, "Transaction label", "Lunch");
    open(&mut app, "Choose signers");
    choose(&mut app, 1);
    choose(&mut app, 3);
    open(&mut app, "Start demo");
    app
}

#[test]
fn review_requires_a_private_label_and_the_exact_threshold() {
    let mut app = example();
    fill(&mut app, "Transaction label", " \u{200b}");
    open(&mut app, "Choose signers");
    let label = node(&app, Role::TextField, "Transaction label");
    assert_eq!(app.focus(), Some(label.id));
    assert!(label.states.contains(States::INVALID));
    assert!(!label.relations.described_by.is_empty());
    fill(&mut app, "Transaction label", "Lunch");
    open(&mut app, "Choose signers");
    assert!(text(&app, "Choose 2 of 3"));
    assert!(node(&app, Role::Button, "Start demo")
        .states
        .contains(States::DISABLED));
    choose(&mut app, 2);
    choose(&mut app, 3);
    assert!(node(&app, Role::Button, "Start demo").actions.press);
    open(&mut app, "Start demo");
    assert!(text(&app, "Show QR") && text(&app, "Asked over Nostr"));
    assert!(!present(&app, "Sign as 1") && !present(&app, "Broadcast"));
}

#[test]
fn simulated_actions_alone_create_a_waiting_payment_and_labelled_change() {
    let mut app = prepared();
    assert!(text(&app, "Plug in"));
    let status = node(&app, Role::StatusBar, "Wallet status");
    let notice = node(&app, Role::Text, "Notice");
    assert_eq!(notice.parent, Some(status.id));
    assert_eq!(notice.value, Some(A11yValue::Text(NOTICE.into())));
    let first = node(&app, Role::Button, "Sign as 1").id;
    act(&mut app, first, A11yAction::Press);
    assert!(text(&app, "Signed"));
    assert_ne!(
        app.perform_a11y(first, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert!(!present(&app, "Broadcast"));
    open(&mut app, "Sign as 3");
    assert!(text(&app, "Ready to broadcast"));
    open(&mut app, "Broadcast");
    assert!(text(&app, "Demo only. Nothing was broadcast."));
    open(&mut app, "Transactions");
    assert!(row_has(&app, "Row 1", "Lunch"));
    assert!(row_has(&app, "Row 1", "Waiting"));
    assert!(!present(&app, "Notice"));
    open(&mut app, COINS);
    assert!(app.a11y_snapshot().to_json().contains("Change: Lunch"));
}

#[test]
fn own_recipient_refusal_preserves_uri_amount_and_offers_a_fresh_address() {
    let mut app = start(2.);
    let w = fixtures::normal();
    let old = w.issuance.open_requests().next().unwrap().address;
    fill(
        &mut app,
        "Address 1",
        &format!("bitcoin:{old}?amount=0.0001"),
    );
    open(&mut app, "Review");
    assert!(text(&app, "This wallet address is unavailable."));
    open(&mut app, "Use a new address");
    let next = node(&app, Role::TextField, "Address 1").text.unwrap().value;
    assert_ne!(next, old);
    assert_eq!(
        node(&app, Role::TextField, "Amount 1 in sats")
            .text
            .unwrap()
            .value,
        "10000"
    );
    open(&mut app, "Review");
    open(&mut app, "Cancel draft");
    open(&mut app, "Addresses");
    check_last_change(app, w);
}
fn check_last_change(mut app: App, w: WalletSnapshot) {
    let table = node(&app, Role::Table, "Addresses").id;
    act(&mut app, table, A11yAction::Focus);
    press(&mut app, Key::End);
    let index = w.issuance.highest_issued(Chain::Change).unwrap() + 1;
    assert!(text(&app, &format!("Change {index}")));
    assert!(text(&app, "Reserved"));
}

#[test]
fn uri_label_cannot_replace_the_private_label_and_reuse_requires_a_choice() {
    let mut app = start(1.);
    fill(
        &mut app,
        "Address 1",
        &format!("bitcoin:{DEST}?amount=0.0001&label=FromURI"),
    );
    open(&mut app, "Add recipient");
    fill(&mut app, "Address 2", DEST);
    fill(&mut app, "Amount 2 in sats", "5000");
    open(&mut app, "Review");
    assert!(text(&app, "Recipient address reused"));
    assert!(!present(&app, "Choose signers"));
    open(&mut app, "Continue");
    assert_eq!(
        node(&app, Role::TextField, "Transaction label")
            .text
            .unwrap()
            .value,
        ""
    );
    assert!(present(&app, "Transaction diagram"));
}

#[test]
fn manual_coin_control_handles_missing_labels_and_explicit_unfreeze() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    open(&mut app, "Coin control");
    open(&mut app, "Unfreeze and pick 3");
    open(&mut app, "Pick 4");
    open(&mut app, "Use coins");
    open(&mut app, "Review");
    assert!(present(&app, "Input 2 label"));
    fill(&mut app, "Transaction label", "Lunch");
    open(&mut app, "Choose signers");
    assert!(text(&app, "Choose 2 of 3"));
}

#[test]
fn saved_draft_causes_a_reuse_warning_and_never_shares_change() {
    let mut app = example();
    open(&mut app, "Save draft");
    open(&mut app, "Fill example");
    open(&mut app, "Review");
    assert!(text(&app, "Recipient address reused"));
    open(&mut app, "Edit payment");
    open(&mut app, "Cancel draft");
    open(&mut app, "Resume draft 1");
    open(&mut app, "Review");
    assert!(present(&app, "Transaction diagram"));
}

fn reach(app: &mut App, name: &str) {
    for _ in 0..30 {
        let snap = app.a11y_snapshot();
        let focus = snap.node(app.focus().unwrap()).unwrap();
        if focus.name == name {
            assert!(!focus.bounds.is_empty());
            return;
        }
        press(app, Key::Tab);
    }
    panic!("keyboard never reached {name}")
}

#[test]
fn keyboard_only_walkthrough_works_at_both_text_sizes() {
    for scale in [1., 2.] {
        let mut app = wallet(fixtures::normal());
        app.set_theme(Theme::light().with_text_scale(scale));
        app.resize(MIN_SIZE, 1.);
        for key in [Key::Down, Key::Enter, Key::F6, Key::F6] {
            press(&mut app, key);
        }
        for name in ["Fill example", "Review"] {
            reach(&mut app, name);
            press(&mut app, Key::Enter);
        }
        reach(&mut app, "Transaction label");
        app.handle(Event::Text("Coffee".into()));
        for name in [
            "Choose signers",
            "Select Signer 1",
            "Select Signer 2",
            "Start demo",
            "Sign as 1",
            "Sign as 2",
            "Broadcast",
        ] {
            reach(&mut app, name);
            press(&mut app, Key::Space);
        }
        assert!(text(&app, "Demo only. Nothing was broadcast."));
    }
}

#[path = "send/refresh.rs"]
mod refresh;

#[path = "send/amounts.rs"]
mod amounts;

#[path = "send/drafts.rs"]
mod drafts;

#[path = "send/commands.rs"]
mod commands;

#[path = "send/scroll.rs"]
mod scroll;

#[path = "send/access.rs"]
mod access;

#[path = "send/responses.rs"]
mod responses;

#[path = "send/funding.rs"]
mod funding;

#[path = "send/composition.rs"]
mod composition;

#[path = "send/continuity.rs"]
mod continuity;

#[path = "send/coin_refresh.rs"]
mod coin_refresh;

#[path = "send/pending.rs"]
mod pending;

#[path = "send/warnings.rs"]
mod warnings;

#[cfg(target_os = "macos")]
#[path = "send/pointer.rs"]
mod pointer;

#[path = "send/answers.rs"]
mod answers;

#[path = "send/focus.rs"]
mod focus;

#[path = "send/identity.rs"]
mod identity;
