use super::*;
use crate::{fixtures, Chain};
use ofw_ui::{A11yAction, A11yResult, Event, Role};
fn action(app: &mut App, role: Role, name: &str, action: A11yAction) {
    let id = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.name == name && n.role == role)
        .unwrap_or_else(|| panic!("missing {name}"))
        .id;
    assert_eq!(app.perform_a11y(id, action, None).0, A11yResult::Handled);
}
fn click(app: &mut App, name: &str) {
    action(app, Role::Button, name, A11yAction::Press);
}
fn fill(app: &mut App, name: &str, value: &str) {
    action(app, Role::TextField, name, A11yAction::Focus);
    app.handle(Event::Text(value.into()));
}
fn book(app: &App) -> &Issuance {
    &workspace(app.root()).unwrap().receive.book
}
fn post(app: &mut App) {
    click(app, "Fill example");
    click(app, "Review");
    if app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.name == "Continue")
    {
        click(app, "Continue");
    }
    fill(app, "Transaction label", "Coffee");
    click(app, "Choose signers");
    for n in [1, 3] {
        action(
            app,
            Role::CheckBox,
            &format!("Select Signer {n}"),
            A11yAction::Toggle,
        );
    }
    for name in ["Start demo", "Sign as 1", "Sign as 3", "Broadcast"] {
        click(app, name);
    }
}
#[test]
fn stale_snapshots_cannot_reissue_an_outpoint() {
    let mut app = wallet(fixtures::normal());
    click(&mut app, "Send");
    post(&mut app);
    let _ = replace_snapshot(&mut app, fixtures::normal());
    click(&mut app, "New payment");
    post(&mut app);
    let points: Vec<_> = book(&app)
        .addresses()
        .filter(|a| a.chain == Chain::Change)
        .filter_map(|a| a.outpoint.as_ref())
        .collect();
    let unique: std::collections::BTreeSet<_> = points.iter().collect();
    assert_eq!(points.len(), unique.len());
}
#[test]
fn refresh_only_rechecks_and_never_allocates_change() {
    let mut w = fixtures::normal();
    let before = w.issuance.highest_issued(Chain::Change);
    let mut app = wallet(w.clone());
    click(&mut app, "Send");
    fill(
        &mut app,
        "Address 1",
        "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c",
    );
    fill(&mut app, "Amount 1 in sats", "809756");
    click(&mut app, "Review");
    assert!(app.a11y_snapshot().to_json().contains("Choose signers"));
    assert_eq!(book(&app).highest_issued(Chain::Change), before);
    w.coins.retain(|c| c.amount != 810_000);
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(book(&app).highest_issued(Chain::Change), before);
    assert!(!app.a11y_snapshot().to_json().contains("Choose signers"));
}

#[test]
fn payment_skips_the_saved_drafts_vanished_outpoint() {
    let mut w = fixtures::normal();
    let point = format!("{:064x}:1", u64::MAX);
    let mut coin = w.coins[0].clone();
    coin.outpoint = point.clone();
    coin.confirmations = 1;
    coin.amount = 100000;
    coin.frozen = false;
    coin.label = None;
    w.balance.confirmed += coin.amount;
    w.coins.push(coin);
    let mut app = wallet(w);
    for step in [
        "Send",
        "Fill example",
        "Coin control",
        "Pick 9",
        "Use coins",
        "Review",
    ] {
        click(&mut app, step);
    }
    fill(&mut app, "Input 1 label", "Reserved coin");
    click(&mut app, "Save draft");
    let _ = replace_snapshot(&mut app, fixtures::normal());
    post(&mut app);
    assert!(book(&app)
        .addresses()
        .all(|a| a.outpoint.as_ref() != Some(&point)));
}
