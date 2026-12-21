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
