use super::*;

const AMOUNT: &str = "Amount 1 in sats";
const ADDRESS: &str = "Address 1";

fn begin_mark(app: &mut App, name: &str) {
    fill(app, name, "");
    app.handle(Event::ImePreedit {
        text: "0".into(),
        caret: 1,
    });
}

#[test]
fn cancelling_a_mark_keeps_the_new_focus() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    begin_mark(&mut app, ADDRESS);
    open(&mut app, "Review");
    let address = node(&app, Role::TextField, ADDRESS).id;
    let amount = node(&app, Role::TextField, AMOUNT).id;
    act(&mut app, amount, A11yAction::Focus);
    let _ = app.cancel_composition(address);
    assert_eq!(app.focus(), Some(amount));
    app.handle(Event::Text("7".into()));
    assert!(text(&app, "300007"));
    assert!(text(&app, DEST));
}

#[test]
fn restoring_an_address_warning_keeps_focus_on_the_refused_amount() {
    let mut app = start(1.);
    fill(&mut app, ADDRESS, "bad");
    open(&mut app, "Review");
    begin_mark(&mut app, AMOUNT);
    open(&mut app, "Review");
    let amount = node(&app, Role::TextField, AMOUNT).id;
    app.handle(Event::ImeCommit("x".repeat(70_000)));
    assert_eq!(app.focus(), Some(amount));
    let address = node(&app, Role::TextField, ADDRESS);
    assert!(address.states.contains(States::INVALID));
    assert!(!address.relations.described_by.is_empty());
    assert!(text(&app, "Enter a valid signet address or link."));
    check(&app);
}
