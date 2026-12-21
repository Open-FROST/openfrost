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
