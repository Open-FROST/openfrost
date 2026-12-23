use super::*;
fn inspected(app: &mut App, title: &str, last: &str) {
    node(app, Role::Dialog, title);
    open(app, "Code points");
    let codes = node(app, Role::Text, "Code points");
    assert!(matches!(codes.value,Some(A11yValue::Text(value)) if value.ends_with(last)));
    open(app, "Done");
}

#[test]
fn distinguish_recent_choices_and_read_the_full_label() {
    let mut w = fixtures::empty();
    for suffix in ["A", "B"] {
        w.issuance
            .open(&format!("{}{suffix}", "[".repeat(70)))
            .unwrap();
    }
    let mut app = wallet(w);
    open(&mut app, "Receive");
    for (i, last) in [(1, "U+0041"), (2, "U+0042")] {
        assert!(app
            .a11y_snapshot()
            .nodes
            .iter()
            .any(|n| n.name.starts_with(&format!("Use {i} "))));
        let id = node(&app, Role::Button, &format!("Read {i}")).id;
        act(&mut app, id, A11yAction::Focus);
        press(&mut app, Key::Enter);
        inspected(&mut app, "Payment label", last);
        assert_eq!(app.focus(), Some(id));
    }
    let row = node(&app, Role::Row, "Row 1").id;
    act(&mut app, row, A11yAction::Press);
    open(&mut app, "Read label");
    inspected(&mut app, "Payment label", "U+0042");
}

#[test]
fn row_activation_inspects_each_record_label() {
    let mut w = fixtures::normal();
    w.transactions[0].label = Some(format!("{}A", "[".repeat(70)));
    w.coins[0].label = Some(format!("{}B", "[".repeat(70)));
    let mut app = wallet(w);
    for (section, title, last) in [
        ("Transactions", "Transaction label", "U+0041"),
        (COINS, "Coin label", "U+0042"),
        ("Addresses", "Address label", "U+0065"),
    ] {
        open(&mut app, section);
        let id = node(&app, Role::Row, "Row 1").id;
        act(&mut app, id, A11yAction::Press);
        inspected(&mut app, title, last);
        let table = app.focus().unwrap();
        assert_eq!(app.a11y_snapshot().node(table).unwrap().role, Role::Table);
        press(&mut app, Key::Enter);
        inspected(&mut app, title, last);
    }
}

#[test]
fn payment_review_and_coin_picker_offer_unabridged_details() {
    let mut app = wallet(fixtures::normal());
    for title in ["Send", "Fill example", "Coin control", "ID 1"] {
        open(&mut app, title);
    }
    inspected(&mut app, "Selected outpoint", "U+0030");
    open(&mut app, "Label 1");
    inspected(&mut app, "Coin label", "U+0065");
    for title in ["Use coins", "Review", "Payment details", "Address 1"] {
        open(&mut app, title);
    }
    inspected(&mut app, "Recipient 1", "U+0063");
    open(&mut app, "Back to review");
    node(&app, Role::Group, "Transaction diagram");
}

#[test]
fn wide_mark_sequences_escape_without_clipping_or_losing_scalars() {
    let mut w = fixtures::normal();
    w.name = format!("A{}", "\u{093e}".repeat(80));
    for scale in [1., 2.] {
        let mut app = wallet(w.clone());
        app.set_theme(ofw_ui::Theme::light().with_text_scale(scale));
        app.resize(ofw_app::MIN_SIZE, 1.);
        open(&mut app, "Name");
        let Some(A11yValue::Text(value)) = node(&app, Role::Text, "Sanitized text").value else {
            panic!("missing sanitized text")
        };
        assert_eq!(value, format!("A{}", "[U+093E]".repeat(80)));
        open(&mut app, "Code points");
        let value = node(&app, Role::Text, "Code points").value;
        assert_eq!(
            value,
            Some(A11yValue::Text(
                format!("U+0041{}", " U+093E".repeat(80)).into()
            ))
        );
    }
}
