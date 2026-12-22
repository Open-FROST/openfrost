use super::*;
use ofw_ui::{A11yAction, A11yResult, Event, Role};
fn click(app: &mut App, name: &str) {
    let id = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.role == Role::Button && n.name == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .id;
    assert_eq!(
        app.perform_a11y(id, A11yAction::Press, None).0,
        A11yResult::Handled
    );
}

#[test]
fn import_changes_no_address_owner_state_or_high_water_mark() {
    let w = crate::fixtures::normal();
    let before = w.issuance.clone();
    let addr = before.addresses().next().unwrap().address;
    let mut app = wallet(w);
    for action in ["Settings", "Wallet", "Import labels"] {
        click(&mut app, action);
    }
    let input = format!(r#"{{"type":"addr","ref":"{addr}","label":"Replace"}}"#);
    app.handle(Event::Paste(input));
    click(&mut app, "Preview import");
    assert!(app
        .a11y_snapshot()
        .to_json()
        .contains("Would apply 1 label"));
    assert_eq!(workspace(app.root()).unwrap().receive.book, before);
}
