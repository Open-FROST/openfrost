use super::*;
use ofw_ui::{A11yAction, A11yResult};

fn hit(app: &mut App, name: &str) {
    activate(app, Role::Button, name);
}

fn field(app: &mut App, title: &str, text: &str) {
    let id = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.name == title && n.role == Role::TextField)
        .unwrap()
        .id;
    let _ = app.set_focus(Some(id));
    app.handle(Event::Text(text.into()));
}

fn start() -> App {
    let mut app = wallet(fixtures::normal());
    app.resize(MIN_SIZE, 1.);
    hit(&mut app, "Send");
    app
}

#[test]
fn refused() {
    let mut app = start();
    let w = fixtures::normal();
    field(
        &mut app,
        "Address 1",
        w.issuance.open_requests().next().unwrap().address,
    );
    hit(&mut app, "Review");
    assert_png(&mut app, "send-refusal", MIN_SIZE);
}

#[test]
fn reuse() {
    let mut app = start();
    for name in [
        "Fill example",
        "Review",
        "Save draft",
        "Fill example",
        "Review",
    ] {
        hit(&mut app, name);
    }
    assert_png(&mut app, "send-reuse", MIN_SIZE);
}

#[test]
fn through_signing() {
    let mut app = start();
    hit(&mut app, "Fill example");
    assert_png(&mut app, "send-compose", MIN_SIZE);
    hit(&mut app, "Coin control");
    assert_png(&mut app, "send-coins", MIN_SIZE);
    hit(&mut app, "Use coins");
    hit(&mut app, "Review");
    assert_png(&mut app, "send-review", MIN_SIZE);
    field(&mut app, "Transaction label", "Lunch");
    hit(&mut app, "Choose signers");
    select(&mut app);
    assert_png(&mut app, "send-pick", MIN_SIZE);
    hit(&mut app, "Start demo");
    hit(&mut app, "Sign as 1");
    assert_png(&mut app, "send-signing", MIN_SIZE);
    hit(&mut app, "Sign as 3");
    assert_png(&mut app, "send-ready", MIN_SIZE);
    hit(&mut app, "Broadcast");
    assert_png(&mut app, "send-recorded", MIN_SIZE);
}

fn select(app: &mut App) {
    for slot in [1, 3] {
        let id = app
            .a11y_snapshot()
            .nodes
            .into_iter()
            .find(|n| n.name == format!("Select Signer {slot}"))
            .unwrap()
            .id;
        assert_eq!(
            app.perform_a11y(id, A11yAction::Toggle, None).0,
            A11yResult::Handled
        );
    }
}
