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
fn coin_metadata_and_order_keep_the_shortfall_under_a_mark() {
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

const SHORT: &str = "Not enough funds including the fee.";
const AMOUNT: &str = "Amount 1 in sats";

fn shortfall(manual: bool) -> App {
    let mut app = start(1.);
    fill(&mut app, "Address 1", DEST);
    if manual {
        fill(&mut app, AMOUNT, "5000000");
        for name in ["Coin control", "Pick 2", "Use coins"] {
            open(&mut app, name);
        }
    } else {
        fill(&mut app, AMOUNT, "40000000");
    }
    open(&mut app, "Review");
    assert!(text(&app, SHORT));
    app
}

#[test]
#[ignore = "Pending Send validation"]
fn an_unpicked_amount_change_keeps_the_shortfall() {
    let mut app = shortfall(true);
    let mut w = fixtures::normal();
    w.coins[3].amount += 1;
    w.balance.confirmed += 1;
    let _ = replace_snapshot(&mut app, w);
    assert!(text(&app, SHORT));
}

#[test]
fn an_unpicked_label_and_a_reorder_keep_the_shortfall() {
    let mut app = shortfall(true);
    let mut w = fixtures::normal();
    w.coins[3].label = Some("Other".into());
    w.coins.reverse();
    let _ = replace_snapshot(&mut app, w);
    assert!(text(&app, SHORT));
}

#[test]
#[ignore = "Pending Send validation"]
fn freezing_a_coin_keeps_the_automatic_shortfall() {
    let mut app = shortfall(false);
    let mut w = fixtures::normal();
    w.coins[1].frozen = true;
    let _ = replace_snapshot(&mut app, w);
    assert!(text(&app, SHORT));
}

#[test]
#[ignore = "Pending Send validation"]
fn only_confirmed_funds_cover_an_automatic_shortfall() {
    let mut app = shortfall(false);
    let mut w = fixtures::normal();
    let mut coin = w.coins[0].clone();
    coin.outpoint = format!("{:064x}:0", 100);
    coin.amount = 50_000_000;
    w.balance.unconfirmed += coin.amount;
    w.coins.push(coin.clone());
    let _ = replace_snapshot(&mut app, w.clone());
    assert!(text(&app, SHORT));
    w.coins.last_mut().unwrap().confirmations = 1;
    w.balance.unconfirmed -= coin.amount;
    w.balance.confirmed += coin.amount;
    let _ = replace_snapshot(&mut app, w);
    assert!(!text(&app, SHORT));
}

#[test]
#[ignore = "Pending Send validation"]
fn a_higher_rate_keeps_the_shortfall() {
    let mut app = shortfall(true);
    super::composition::set_field(&mut app, "Fee rate", "5");
    assert!(text(&app, SHORT));
}

#[test]
#[ignore = "Pending Send validation"]
fn a_larger_amount_keeps_the_shortfall() {
    let mut app = shortfall(true);
    super::composition::set_field(&mut app, AMOUNT, "6000000");
    assert!(text(&app, SHORT));
}

#[test]
#[ignore = "Pending Send validation"]
fn picking_enough_funds_clears_the_coin_control_warning() {
    let mut app = shortfall(true);
    open(&mut app, "Coin control");
    assert!(text(&app, SHORT));
    open(&mut app, "Pick 4");
    assert!(!text(&app, SHORT));
    open(&mut app, "Use coins");
    assert!(!text(&app, SHORT));
}

fn announced(effects: &[ofw_ui::AppEffect], message: &str, count: usize) {
    use ofw_ui::{Announcement, AppEffect};
    let mut spoken = effects.iter().filter_map(|e| match e {
        AppEffect::Announce(a) => Some(a),
        _ => None,
    });
    let expected = Announcement::polite(message);
    assert!(spoken.by_ref().all(|a| *a == expected));
    assert_eq!(
        effects
            .iter()
            .filter(|e| matches!(e, AppEffect::Announce(_)))
            .count(),
        count
    );
}

#[test]
#[ignore = "Pending Send validation"]
fn only_a_new_or_changed_refresh_warning_is_spoken_once_politely() {
    let mut app = shortfall(true);
    let mut w = fixtures::normal();
    w.coins[1].frozen = true;
    let frozen = "Unfreeze the selected coins first.";
    announced(&replace_snapshot(&mut app, w.clone()), frozen, 1);
    assert!(text(&app, frozen));
    announced(&replace_snapshot(&mut app, w.clone()), frozen, 0);
    w.coins[1].frozen = false;
    w.coins[1].amount += 2_000_000;
    w.balance.confirmed += 2_000_000;
    announced(&replace_snapshot(&mut app, w), SHORT, 0);
    assert!(!text(&app, frozen));
    announced(&replace_snapshot(&mut app, fixtures::normal()), SHORT, 1);
    assert!(text(&app, SHORT));
    let id = node(&app, Role::TextField, AMOUNT).id;
    act(&mut app, id, A11yAction::Focus);
    act(&mut app, id, A11yAction::SetSelection(0, 7));
    announced(&app.handle(Event::Text("1".into())), SHORT, 0);
    assert!(text(&app, "Amount below the dust limit."));
}

#[test]
#[ignore = "Pending stable button ids"]
fn review_keeps_its_id_across_warnings_coin_control_and_refresh() {
    let mut app = start(1.);
    let review = node(&app, Role::Button, "Review").id;
    let same = |app: &App| assert_eq!(node(app, Role::Button, "Review").id, review);
    open(&mut app, "Review");
    same(&app);
    for (field, value) in [
        ("Address 1", DEST),
        (AMOUNT, "1"),
        (AMOUNT, "40000000"),
        ("Fee rate", "8"),
    ] {
        super::composition::set_field(&mut app, field, value);
        same(&app);
    }
    open(&mut app, "Coin control");
    open(&mut app, "Use coins");
    same(&app);
    let mut w = fixtures::normal();
    w.coins[1].frozen = true;
    let _ = replace_snapshot(&mut app, w);
    same(&app);
}
