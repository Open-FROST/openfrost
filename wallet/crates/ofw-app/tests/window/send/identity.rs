use super::composition::set_field;
use super::*;

const OTHER: &str = "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx";

fn value(app: &App, name: &str) -> String {
    let field = node(app, Role::TextField, name).text.unwrap();
    field.value.to_string()
}
fn refuses(app: &mut App, id: NodeId) {
    assert_ne!(
        app.perform_a11y(id, A11yAction::Press, None).0,
        A11yResult::Handled
    );
}
fn three() -> App {
    let mut app = start(1.);
    for name in ["Add recipient", "Add recipient"] {
        open(&mut app, name);
    }
    for (i, text) in ["A", "B", "C"].iter().enumerate() {
        set_field(&mut app, &format!("Address {}", i + 1), text);
    }
    app
}

#[test]
fn a_held_remove_button_follows_its_recipient() {
    let mut app = three();
    let a = node(&app, Role::Button, "Remove 1").id;
    let b = node(&app, Role::Button, "Remove 2").id;
    act(&mut app, a, A11yAction::Press);
    assert_eq!(value(&app, "Address 1"), "B");
    act(&mut app, b, A11yAction::Press);
    assert_eq!(value(&app, "Address 1"), "C", "deleted the wrong recipient");
    for name in ["Add recipient", "Add recipient"] {
        open(&mut app, name);
    }
    for gone in [a, b] {
        assert!(app.a11y_snapshot().node(gone).is_none());
        refuses(&mut app, gone);
    }
}

#[test]
fn a_held_replacement_button_follows_its_recipient() {
    let mut app = three();
    let w = fixtures::normal();
    let own = w.issuance.open_requests().next().unwrap().address;
    set_field(&mut app, "Address 1", DEST);
    set_field(&mut app, "Address 2", own);
    set_field(&mut app, "Address 3", OTHER);
    for i in 1..=3 {
        set_field(&mut app, &format!("Amount {i} in sats"), "5000");
    }
    open(&mut app, "Review");
    let fresh = node(&app, Role::Button, "Use a new address").id;
    open(&mut app, "Remove 1");
    assert_eq!(node(&app, Role::Button, "Use a new address").id, fresh);
    act(&mut app, fresh, A11yAction::Press);
    assert_ne!(value(&app, "Address 1"), own);
    assert_eq!(value(&app, "Address 2"), OTHER);
    set_field(&mut app, "Address 2", own);
    open(&mut app, "Review");
    assert_ne!(node(&app, Role::Button, "Use a new address").id, fresh);
}

fn save(app: &mut App, label: &str) {
    for name in ["Fill example", "Review"] {
        open(app, name);
    }
    if present(app, "Continue") {
        open(app, "Continue");
    }
    fill(app, "Transaction label", label);
    open(app, "Save draft");
}

#[test]
fn a_held_resume_button_follows_its_draft() {
    let mut app = start(1.);
    save(&mut app, "First");
    save(&mut app, "Second");
    let first = node(&app, Role::Button, "Resume draft 1").id;
    let second = node(&app, Role::Button, "Resume draft 2").id;
    act(&mut app, first, A11yAction::Press);
    assert_eq!(node(&app, Role::Button, "Resume draft 1").id, second);
    assert!(!present(&app, "Resume draft 2"));
    refuses(&mut app, first);
    open(&mut app, "Cancel draft");
    act(&mut app, second, A11yAction::Press);
    assert!(!present(&app, "Resume draft 1"));
    open(&mut app, "Review");
    assert_eq!(value(&app, "Transaction label"), "Second");
}

#[test]
fn a_filled_example_keeps_the_fields_of_its_recipient() {
    let mut app = start(1.);
    let id = node(&app, Role::TextField, "Address 1").id;
    open(&mut app, "Fill example");
    assert_eq!(node(&app, Role::TextField, "Address 1").id, id);
}
