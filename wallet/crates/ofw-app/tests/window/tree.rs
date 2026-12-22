use super::*;
use ofw_app::replace_snapshot;
use ofw_ui::{sats_a11y_value, MAX_BTC_SATS};

#[test]
fn landmarks_expose_threshold_network_balance_backend_and_all_signers() {
    let w = fixtures::normal();
    let total = w.balance.confirmed + w.balance.unconfirmed;
    let app = wallet(w);
    check(&app);
    let rail = node(&app, Role::Navigation, "Wallet sections");
    assert_eq!(rail.children.len(), 7);
    assert_eq!(app.focus(), Some(rail.id));
    assert!(node(&app, Role::Button, COINS).actions.press);
    node(&app, Role::Header, "Wallet header");
    node(&app, Role::Heading, "North Shore");
    assert!(text(&app, "2 of 3 signers") && text(&app, "Signet network"));
    let balance = node(&app, Role::Text, "Wallet balance");
    assert_eq!(balance.value, Some(sats_a11y_value(Some(total))));
    signer_and_queue_status(&app);
}

fn signer_and_queue_status(app: &App) {
    let status = node(app, Role::StatusBar, "Wallet status");
    assert_eq!(status.children.len(), 5);
    let requests = node(app, Role::Text, "Nostr requests");
    assert_eq!(
        requests.value,
        Some(A11yValue::int(1, "1 waiting on Nostr"))
    );
    let backend = node(app, Role::Text, "Backend status");
    assert_eq!(
        backend.value,
        Some(A11yValue::int(
            275_041,
            "Bitcoin Core connected, block 275,041"
        ))
    );
    assert!(["Here", "Waiting", "Offline"].iter().all(|s| text(app, s)));
}

fn table(app: &App, name: &str, headers: &[&str], count: usize) {
    let snap = app.a11y_snapshot();
    let data = node(app, Role::Table, name);
    assert_eq!(data.table_info.unwrap().rows, count);
    let header = node(app, Role::Row, "Column headers");
    let first = node(app, Role::Row, "Row 1");
    assert_eq!(first.children.len(), headers.len());
    for (column, &title) in headers.iter().enumerate() {
        let id = header.children[column];
        let head = snap.node(id).unwrap();
        assert_eq!(head.role, Role::ColumnHeader);
        assert_eq!(head.name, title);
        assert!(head.actions.press);
        let cell = snap.node(first.children[column]).unwrap();
        assert_eq!(cell.relations.headers, [id]);
    }
}

#[test]
fn both_tables_have_sortable_headers_exact_amounts_and_label_fallbacks() {
    let mut app = wallet(fixtures::normal());
    table(
        &app,
        "Transactions",
        &["Date", "Label", "Amount", "Confirmations"],
        12,
    );
    assert!(row_has(&app, "Row 1", "Waiting"));
    assert!(text(&app, "No label"));
    let debit = A11yValue::int(-28_000, "-0.00028000 BTC");
    assert!(app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.value.as_ref() == Some(&debit)));
    open(&mut app, COINS);
    table(
        &app,
        "Coins",
        &["Label", "Amount", "Confirmations", "Status"],
        8,
    );
    assert!(text(&app, "Needs a label") && text(&app, "Frozen"));
    assert!(node(&app, Role::Button, "Freeze")
        .states
        .contains(States::DISABLED));
}

#[test]
fn replace_snapshot_recounts_blank_labels_and_removes_the_badge() {
    let mut w = fixtures::normal();
    w.coins[0].label = Some("  ".into());
    let mut app = wallet(w.clone());
    open(&mut app, "Coins, 2 need a label");
    for coin in &mut w.coins {
        coin.label = Some("Reserve".into());
    }
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    open(&mut app, "Coins");
    assert!(!text(&app, "Needs a label"));
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.name.contains("need a label")));
}

#[test]
fn empty_views_explain_where_future_rows_come_from() {
    let mut app = wallet(fixtures::empty());
    let tx = node(&app, Role::Table, "Transactions");
    assert!(tx.description.unwrap().contains("payments"));
    open(&mut app, "Coins");
    let coins = node(&app, Role::Table, "Coins");
    assert!(coins.description.unwrap().contains("Unspent"));
    assert!(app.a11y_snapshot().nodes.iter().all(|n| n.name != "Freeze"));
}

#[test]
fn hostile_labels_escape_for_speech_and_supply_limits_remain_exact() {
    let mut app = wallet(fixtures::hostile());
    for page in ["Transactions", COINS] {
        open(&mut app, page);
        let snap = app.a11y_snapshot();
        let json = snap.to_json();
        assert!(json.contains("[U+202E RLO]") && json.contains("[LF]"));
        assert!(!json.contains('\u{202e}'));
        assert!(snap.nodes.iter().any(|n| n.role == Role::Cell &&
            matches!(&n.value, Some(A11yValue::Int { value: Some(v), text }) if *v == MAX_BTC_SATS as i64 && text.contains("21000000.00000000 BTC"))));
    }
}

#[test]
fn accessibility_can_select_and_toggle_a_coin() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, COINS);
    let row = node(&app, Role::Row, "Row 2").id;
    act(&mut app, row, A11yAction::Select);
    let freeze = node(&app, Role::Button, "Freeze").id;
    act(&mut app, freeze, A11yAction::Press);
    assert!(row_has(&app, "Row 2", "Frozen"));
    let unfreeze = node(&app, Role::Button, "Unfreeze").id;
    act(&mut app, unfreeze, A11yAction::Press);
    assert!(row_has(&app, "Row 2", "Available"));
}

#[test]
fn page_titles_are_headings_inside_the_named_main_area() {
    let mut app = wallet(fixtures::normal());
    for (section, title) in [
        ("Transactions", "Transactions"),
        (COINS, "Coins"),
        ("Send", "Send"),
    ] {
        open(&mut app, section);
        let main = node(&app, Role::Main, title);
        let heading = node(&app, Role::Heading, title);
        let parent = if section == "Send" {
            let pane = node(&app, Role::Group, "Scrollable content");
            assert_eq!(pane.parent, Some(main.id));
            pane.id
        } else {
            main.id
        };
        assert_eq!(heading.parent, Some(parent));
    }
}

#[test]
fn a_label_made_of_controls_is_escaped_instead_of_silently_dropped() {
    let mut w = fixtures::normal();
    w.transactions[0].label = Some("\n\t".into());
    w.coins[0].label = Some("\u{2028}".into());
    let mut app = wallet(w);
    assert!(row_has(&app, "Row 1", "[LF][U+0009]"));
    open(&mut app, "Coins, 2 need a label");
    assert!(row_has(&app, "Row 1", "Needs a label"));
    assert!(app.a11y_snapshot().to_json().contains("[U+2028 LS]"));
}

#[test]
fn invalid_amounts_cannot_wrap_or_publish_a_valid_integer() {
    let mut w = fixtures::normal();
    w.balance.confirmed = u64::MAX;
    w.transactions[0].net = i64::MIN;
    w.coins[0].amount = u64::MAX;
    let mut app = wallet(w);
    assert_eq!(
        node(&app, Role::Text, "Wallet balance").value,
        Some(sats_a11y_value(Some(u64::MAX)))
    );
    assert!(row_has(&app, "Row 1", "Amount invalid"));
    open(&mut app, COINS);
    assert!(row_has(&app, "Row 1", "Amount invalid"));
}

#[test]
fn duplicate_labels_and_amounts_still_identify_the_selected_outpoint() {
    let mut w = fixtures::normal();
    w.coins[1].label = w.coins[0].label.clone();
    w.coins[1].amount = w.coins[0].amount;
    let first = w.coins[0].outpoint.clone();
    let second = w.coins[1].outpoint.clone();
    let mut app = on_coins(w);
    press(&mut app, Key::Space);
    assert!(text(&app, &first));
    press(&mut app, Key::Down);
    assert!(!text(&app, &first) && text(&app, &second));
    press(&mut app, Key::Tab);
    press(&mut app, Key::Enter);
    assert!(row_has(&app, "Row 2", "Frozen"));
    assert!(row_has(&app, "Row 1", "Available"));
}

#[test]
fn even_the_last_digit_of_supply_limit_amounts_is_visible_at_minimum_width() {
    for section in ["Transactions", COINS] {
        let frame = |sats| {
            let mut w = fixtures::normal();
            w.transactions[0].net = sats as i64;
            w.coins[0].amount = sats;
            let mut app = wallet(w);
            app.resize(ofw_app::MIN_SIZE, 1.0);
            open(&mut app, section);
            app.render().pixels().to_vec()
        };
        assert!(frame(MAX_BTC_SATS) != frame(MAX_BTC_SATS - 1), "{section}");
    }
}
