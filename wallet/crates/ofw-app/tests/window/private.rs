use super::*;
use ofw_ui::AppEffect;
// Public watch-only refusal vectors from ofw-wallet/tests/bip329_refusals.rs.
const WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";
const BIP38: &str = "6PRVWUbkzzsbcVac2qwfssoUJAN1Xhrg6bNk8J7Nzm5H7kxEbn2Nh2ZoGg";
const XPRV:&str="xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
const DEST: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
fn refusal(effects: &[AppEffect]) {
    assert!(effects
        .iter()
        .any(|e| matches!(e,AppEffect::Announce(a) if a.text=="Private key refused.")));
    assert!(!effects.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
}
fn safe(app: &App) {
    let tree = app.a11y_snapshot().to_json();
    assert!(![WIF, BIP38, XPRV].iter().any(|key| tree.contains(key)));
    check(app);
}
fn rejected(app: &mut App, name: &str, value: &str) {
    let id = node(app, Role::TextField, name).id;
    act(app, id, A11yAction::Focus);
    let mut paste = Event::Paste(value.into());
    let (_, effects) = app.handle_event_mut(&mut paste);
    safe(app);
    assert!(matches!(paste,Event::Paste(ref text) if text.is_empty()&&text.capacity()==0));
    refusal(&effects);
    let (answer, effects) =
        app.perform_a11y(id, A11yAction::SetText, Some(A11yValue::Text(value.into())));
    assert_eq!(answer, A11yResult::Rejected);
    refusal(&effects);
    safe(app);
}
#[test]
fn settings_and_width_never_publish_refused_keys() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Settings");
    open(&mut app, "Wallet");
    open(&mut app, "Import labels");
    rejected(
        &mut app,
        "BIP-329 text",
        &format!(r#"{{"type":"future","ref":"{WIF}"}}"#),
    );
    rejected(&mut app, "BIP-329 text", &WIF.replace('5', "\\u0035"));
    open(&mut app, "Transactions");
    open(&mut app, "Settings");
    open(&mut app, "Backend");
    rejected(&mut app, "Host", XPRV);
    rejected(&mut app, "Port", BIP38);
    open(&mut app, "Transactions");
    let head = node(&app, Role::Row, "Column headers").id;
    act(&mut app, head, A11yAction::Focus);
    press(&mut app, Key::Menu);
    let name = app
        .a11y_snapshot()
        .node(app.focus().unwrap())
        .unwrap()
        .name
        .clone();
    rejected(&mut app, &name, WIF);
}
#[test]
fn send_and_receive_never_capture_a_key_in_a_draft_or_label() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    rejected(&mut app, "Payment label", WIF);
    open(&mut app, "Send");
    let link = format!("bitcoin:{DEST}?message={WIF}");
    rejected(&mut app, "Address 1", &link);
    rejected(&mut app, "Address 1", &link.replace('5', "%35"));
    rejected(&mut app, "Amount 1 in sats", BIP38);
    rejected(&mut app, "Fee rate", XPRV);
    open(&mut app, COINS);
    open(&mut app, "Send");
    safe(&app);
    assert_eq!(
        node(&app, Role::TextField, "Address 1").text.unwrap().value,
        ""
    );
    for step in [
        "Fill example",
        "Coin control",
        "Pick 4",
        "Use coins",
        "Review",
    ] {
        open(&mut app, step);
    }
    rejected(&mut app, "Transaction label", WIF);
    rejected(&mut app, "Input 1 label", WIF);
}
#[test]
fn composition_and_accessibility_screen_the_whole_edit_and_wipe_events() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let id = node(&app, Role::TextField, "Payment label").id;
    act(&mut app, id, A11yAction::Focus);
    let (start, end) = WIF.split_at(20);
    app.handle(Event::Text(start.into()));
    for mut ev in [
        Event::ImePreedit {
            text: end.into(),
            caret: 0,
        },
        Event::ImeCommit(end.into()),
        Event::ImeReplace {
            range: (20, 20),
            text: end.into(),
        },
        Event::Text(end.into()),
    ] {
        let (_, effects) = app.handle_event_mut(&mut ev);
        safe(&app);
        refusal(&effects);
    }
    range_edits(app, id, end);
}
fn range_edits(mut app: App, id: NodeId, end: &str) {
    for action in [
        A11yAction::InsertText {
            at: 20,
            text: end.into(),
        },
        A11yAction::ReplaceText {
            range: (20, 20),
            text: end.into(),
        },
    ] {
        let (answer, effects) = app.perform_a11y(id, action, None);
        assert_eq!(answer, A11yResult::Rejected);
        refusal(&effects);
        safe(&app);
    }
}
#[test]
fn visible_private_labels_are_refused_before_issuance_and_review() {
    let mut w = fixtures::normal();
    assert!(w.issuance.open(WIF).is_err());
    let mut draft = ofw_app::send::Draft::default();
    draft.payees[0] = ofw_app::send::Payee::new(DEST, "30000");
    let plan = draft.review(&mut w.issuance, &w.coins, &[]).unwrap();
    assert!(plan.labelled(WIF).is_err());
}
#[test]
fn diagram_debug_redacts_labels_even_for_caller_supplied_text() {
    let mut w = fixtures::normal();
    let mut draft = ofw_app::send::Draft::default();
    draft.payees[0] = ofw_app::send::Payee::new(DEST, "30000");
    let mut diagram = draft
        .review(&mut w.issuance, &w.coins, &[])
        .unwrap()
        .diagram()
        .clone();
    diagram.inputs[0].label = Some(WIF.into());
    diagram.outputs[0].label = Some(WIF.into());
    for s in [
        format!("{diagram:?}"),
        format!("{:?}", diagram.inputs),
        format!("{:?}", diagram.outputs),
    ] {
        assert!(!s.contains(WIF));
    }
}

#[test]
fn payee_constructor_retains_only_the_private_key_reason() {
    let mut w = fixtures::normal();
    let mut draft = ofw_app::send::Draft::default();
    let uri = format!("bitcoin:{DEST}?message={WIF}");
    draft.payees[0] = ofw_app::send::Payee::new(&uri, "30000");
    assert!(!draft.payees[0].address.contains(WIF));
    assert!(matches!(
        draft.review(&mut w.issuance, &w.coins, &[]),
        Err(ofw_app::send::Problem::PrivateKeyRefused)
    ));
    assert!(matches!(
        w.issuance.record_payee(&uri),
        Err(ofw_app::send::Problem::PrivateKeyRefused)
    ));
    assert!(matches!(
        w.issuance.open(WIF),
        Err(ofw_app::IssueError::PrivateKeyRefused)
    ));
}
#[test]
fn deleting_a_separator_cannot_publish_a_key() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let id = node(&app, Role::TextField, "Payment label").id;
    act(&mut app, id, A11yAction::Focus);
    let mut split = WIF.to_owned();
    split.insert(10, ' ');
    app.handle(Event::Text(split));
    let (answer, effects) = app.perform_a11y(id, A11yAction::DeleteText { range: (10, 11) }, None);
    assert_eq!(answer, A11yResult::Rejected);
    refusal(&effects);
    safe(&app);
}

#[test]
fn backend_prefill_cannot_bypass_the_input_screen() {
    let mut w = fixtures::normal();
    w.settings.backend.host = WIF.into();
    let mut app = wallet(w);
    open(&mut app, "Settings");
    open(&mut app, "Backend");
    safe(&app);
    assert!(node(&app, Role::TextField, "Host")
        .text
        .unwrap()
        .value
        .is_empty());
}

#[test]
fn borrowed_payees_are_bounded_before_wrapping_or_screening() {
    use ofw_app::send::Problem;
    let mut book = fixtures::normal().issuance;
    let max = ofw_wallet::MAX_BIP21_LEN - "bitcoin:".len();
    let bare = format!("{}{}", " ".repeat(max - WIF.len()), WIF);
    assert!(matches!(
        book.record_payee(&bare),
        Err(Problem::PrivateKeyRefused)
    ));
    for input in [
        format!("{bare} "),
        format!("bitcoin:{bare} "),
        "x".repeat(max * 20),
    ] {
        assert!(matches!(
            book.record_payee(&input),
            Err(Problem::Address(0))
        ));
    }
}

#[test]
fn cancelling_marked_text_preserves_the_selected_separator() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let id = node(&app, Role::TextField, "Payment label").id;
    act(&mut app, id, A11yAction::Focus);
    let mut split = WIF.to_owned();
    split.insert(10, ' ');
    app.handle(Event::Text(split.clone()));
    act(&mut app, id, A11yAction::SetSelection(10, 11));
    app.handle(Event::ImePreedit {
        text: "-".into(),
        caret: 1,
    });
    app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    let field = node(&app, Role::TextField, "Payment label").text.unwrap();
    assert!(field.marked_range.is_none());
    assert_eq!(field.value, split);
}

#[path = "private/edits.rs"]
mod edits;

#[test]
fn a_host_limit_cannot_hide_a_key_assembled_across_a_paste() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Settings");
    open(&mut app, "Backend");
    let id = node(&app, Role::TextField, "Host").id;
    act(&mut app, id, A11yAction::Focus);
    const HOST_LIMIT: usize = 254;
    let start = format!("{} 5", "a".repeat(HOST_LIMIT - WIF.len()));
    app.perform_a11y(
        id,
        A11yAction::SetText,
        Some(A11yValue::Text(start.clone().into())),
    );
    let effects = app.handle(Event::Paste(WIF[1..].into()));
    refusal(&effects);
    assert_eq!(
        node(&app, Role::TextField, "Host").text.unwrap().value,
        start
    );
    safe(&app);
}

#[path = "private/review.rs"]
mod review;

#[path = "private/errors.rs"]
mod errors;
