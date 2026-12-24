use super::*;
fn invalid(app: &App) {
    let v = node(app, Role::Text, "Wallet balance").value;
    assert_eq!(
        v,
        Some(ofw_ui::sats_a11y_value(Some(ofw_ui::MAX_BTC_SATS + 1)))
    );
}

#[test]
fn broadcast_keeps_an_invalid_balance_invalid() {
    for (confirmed, unconfirmed) in [(ofw_ui::MAX_BTC_SATS, 1), (u64::MAX, 1), (1, 0)] {
        let mut w = fixtures::normal();
        w.balance = ofw_app::Balance {
            confirmed,
            unconfirmed,
        };
        let mut app = wallet(w);
        for step in ["Send", "Fill example", "Review"] {
            open(&mut app, step);
        }
        fill(&mut app, "Transaction label", "Test");
        open(&mut app, "Choose signers");
        choose(&mut app, 1);
        choose(&mut app, 3);
        for step in ["Start demo", "Sign as 1", "Sign as 3", "Broadcast"] {
            open(&mut app, step);
        }
        assert!(text(&app, "Demo only. Nothing was broadcast."));
        invalid(&app);
    }
}

#[test]
fn coin_control_refuses_excess_supply_and_publishes_exact_values() {
    let mut w = fixtures::normal();
    w.coins[0].amount = ofw_ui::MAX_BTC_SATS + 1;
    w.coins[1].amount = ofw_ui::MAX_BTC_SATS;
    let mut app = wallet(w);
    open(&mut app, "Send");
    open(&mut app, "Coin control");
    let snap = app.a11y_snapshot();
    for amount in [ofw_ui::MAX_BTC_SATS + 1, ofw_ui::MAX_BTC_SATS] {
        assert!(snap
            .nodes
            .iter()
            .any(|n| n.value == Some(ofw_ui::sats_a11y_value(Some(amount)))));
    }
    assert!(!snap.to_json().contains("2100000000000001"));
}
#[test]
fn details_expose_checked_input_output_change_and_fee_integers() {
    let mut app = example();
    open(&mut app, "Payment details");
    for name in [
        "Input 1 amount",
        "Recipient 1 amount",
        "Change amount",
        "Fee",
    ] {
        let value = node(&app, Role::Text, name).value;
        assert!(matches!(value, Some(A11yValue::Int { value: Some(_), .. })));
    }
}

#[test]
fn adoption_reconciles_both_categories_and_payment_keeps_mismatch_invalid() {
    let mut w = fixtures::normal();
    w.balance.confirmed += 1;
    w.balance.unconfirmed -= 1;
    let mut app = wallet(w);
    invalid(&app);
    let mut w = fixtures::normal();
    w.balance = ofw_app::Balance {
        confirmed: 30308,
        unconfirmed: 0,
    };
    let _ = ofw_app::replace_snapshot(&mut app, w);
    invalid(&app);
    pay(&mut app);
    invalid(&app);
    let w = fixtures::normal();
    let total = w.coins.iter().map(|c| c.amount).sum::<u64>();
    let mut app = wallet(w);
    pay(&mut app);
    assert_eq!(
        node(&app, Role::Text, "Wallet balance").value,
        Some(ofw_ui::sats_a11y_value(Some(total - 30308)))
    );
}
fn pay(app: &mut App) {
    for step in ["Send", "Fill example", "Review"] {
        open(app, step);
    }
    fill(app, "Transaction label", "Test");
    open(app, "Choose signers");
    choose(app, 1);
    choose(app, 3);
    for step in ["Start demo", "Sign as 1", "Sign as 3", "Broadcast"] {
        open(app, step);
    }
    assert!(text(app, "Demo only. Nothing was broadcast."));
}

#[test]
fn duplicate_outpoints_invalidate_the_balance_on_load_and_refresh() {
    for same_category in [true, false] {
        let mut w = fixtures::normal();
        let mut copy = w.coins[1].clone();
        assert!(copy.confirmations > 0);
        if same_category {
            w.balance.confirmed += copy.amount;
        } else {
            copy.confirmations = 0;
            copy.outpoint.make_ascii_uppercase();
            w.balance.unconfirmed += copy.amount;
        }
        w.coins.push(copy);
        invalid(&wallet(w.clone()));
        let mut app = wallet(fixtures::normal());
        open(&mut app, "Send");
        let _ = ofw_app::replace_snapshot(&mut app, w);
        invalid(&app);
    }
}

#[test]
fn malformed_outpoints_invalidate_an_otherwise_matching_balance() {
    let mut w = fixtures::normal();
    let mut copy = w.coins[1].clone();
    let txid = "ab".repeat(32);
    w.coins[1].outpoint = format!("{txid}:0");
    copy.outpoint = format!("{txid}:00");
    w.balance.confirmed += copy.amount;
    w.coins.push(copy);
    invalid(&wallet(w));

    let mut app = wallet(fixtures::normal());
    let mut w = fixtures::normal();
    w.coins[0].outpoint = "invalid:1".into();
    let _ = ofw_app::replace_snapshot(&mut app, w);
    invalid(&app);
}
