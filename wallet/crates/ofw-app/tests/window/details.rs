use super::*;

fn page(app: &App, name: &str) -> String {
    let value = node(app, Role::Text, name).value;
    let Some(A11yValue::Text(value)) = value else {
        panic!("missing page")
    };
    assert!(value.chars().count() <= 1000);
    value
}

#[test]
fn the_keyboard_reaches_each_escaped_page_and_the_code_points() {
    let mut app = wallet(fixtures::hostile());
    press(&mut app, Key::Tab);
    let button = node(&app, Role::Button, "Name").id;
    assert_eq!(app.focus(), Some(button));
    press(&mut app, Key::Enter);
    node(&app, Role::Dialog, "Wallet name");
    let first = page(&app, "Sanitized text");
    assert!(first.contains("Office[U+202E RLO]99[LF]"));
    let mut all = first.clone();
    for _ in 0..12 {
        open(&mut app, "Next");
        all.push_str(&page(&app, "Sanitized text"));
    }
    assert!(all.ends_with(&"a".repeat(12000)));
    open(&mut app, "Previous");
    open(&mut app, "Code points");
    assert!(page(&app, "Code points").starts_with("U+004F U+0066"));
    assert!(page(&app, "Code points").contains("U+202E"));
    press(&mut app, Key::Escape);
    assert_eq!(app.focus(), Some(button));
}

#[test]
fn a_page_boundary_keeps_escapes_and_accents_together() {
    for tail in ["\u{202e}", "e\u{301}"] {
        let mut w = fixtures::normal();
        w.name = format!("{}{tail}end", "a".repeat(999));
        let mut app = wallet(w);
        open(&mut app, "Name");
        assert_eq!(page(&app, "Sanitized text"), "a".repeat(999));
        open(&mut app, "Next");
        let expected = if tail.starts_with('e') {
            tail
        } else {
            "[U+202E RLO]"
        };
        assert_eq!(page(&app, "Sanitized text"), format!("{expected}end"));
        open(&mut app, "Done");
        assert_eq!(app.focus(), Some(node(&app, Role::Button, "Name").id));
    }
}
