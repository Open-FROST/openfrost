use super::drafts::visible_error;
use super::*;
use ofw_app::replace_snapshot;
fn two_payees(scale: f32, amount: &str) -> App {
    let mut app = start(scale);
    open(&mut app, "Fill example");
    open(&mut app, "Add recipient");
    fill(&mut app, "Address 2", DEST);
    fill(&mut app, "Amount 2 in sats", amount);
    app
}
fn check_general_error(app: &App, message: &str) {
    assert_eq!(
        app.focus(),
        Some(node(app, Role::Button, "Fill example").id)
    );
    visible_error(app, message);
}
#[test]
fn unfunded_multiple_outputs_report_the_error_at_focus() {
    let msg = "Not enough funds including the fee.";
    for scale in [2., 1.] {
        let mut app = two_payees(scale, "40000000");
        let review = node(&app, Role::Button, "Review").id;
        let (_, events) = app.perform_a11y(review, A11yAction::Press, None);
        assert!(events
            .iter()
            .any(|e| matches!(e,ofw_ui::AppEffect::Announce(a) if a.text==msg)));
        check_general_error(&app, msg);
    }
}
#[test]
fn changed_funding_keeps_the_reason_in_view() {
    for scale in [2., 1.] {
        let mut app = two_payees(scale, "40000");
        open(&mut app, "Review");
        let mut w = fixtures::normal();
        for coin in &mut w.coins {
            coin.frozen = true;
        }
        let _ = replace_snapshot(&mut app, w);
        check_general_error(&app, "Payment changed. Review it again.");
    }
}

fn shortfall_after_refresh(waiting: bool) {
    let mut app = start(1.);
    fill(&mut app, "Address 1", DEST);
    fill(&mut app, "Amount 1 in sats", "40000000");
    open(&mut app, "Review");
    let warning = "Not enough funds including the fee.";
    assert!(text(&app, warning));
    let rate = node(&app, Role::TextField, "Fee rate").id;
    if waiting {
        act(&mut app, rate, A11yAction::Focus);
        app.handle(Event::ImePreedit {
            text: "0".into(),
            caret: 1,
        });
        open(&mut app, "Review");
    }
    let mut w = fixtures::normal();
    w.coins[1].label = Some("New label".into());
    w.coins[1].confirmations += 1;
    w.coins.reverse();
    let _ = ofw_app::replace_snapshot(&mut app, w);
    if waiting {
        let _ = app.cancel_composition(rate);
    }
    assert!(text(&app, warning));
}

#[test]
fn coin_metadata_and_order_keep_the_visible_shortfall() {
    shortfall_after_refresh(false);
}

#[test]
fn coin_metadata_and_order_keep_the_saved_shortfall() {
    shortfall_after_refresh(true);
}

#[test]
fn newly_eligible_coins_clear_a_shortfall() {
    for unfreeze in [true, false] {
        let mut app = start(1.);
        fill(&mut app, "Address 1", DEST);
        fill(&mut app, "Amount 1 in sats", "29000000");
        open(&mut app, "Review");
        let warning = "Not enough funds including the fee.";
        assert!(text(&app, warning));
        let mut w = fixtures::normal();
        if unfreeze {
            w.coins[2].frozen = false;
        } else {
            w.coins[0].confirmations = 1;
            w.balance.confirmed += w.coins[0].amount;
            w.balance.unconfirmed -= w.coins[0].amount;
        }
        let _ = replace_snapshot(&mut app, w);
        assert!(!text(&app, warning));
        open(&mut app, "Review");
        assert!(present(&app, "Choose signers"));
    }
}
