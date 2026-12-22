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
