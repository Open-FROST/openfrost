use super::*;

fn page(app: &App, name: &str) -> String {
    let value = node(app, Role::Text, name).value;
    let Some(A11yValue::Text(value)) = value else {
        panic!("missing page")
    };
    assert!(value.chars().count() <= 1000);
    value.into_string()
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

#[test]
fn even_the_longest_output_index_has_character_bounds_and_keyboard_details() {
    let mut w = fixtures::normal();
    let raw = format!("{}:{}", "f".repeat(64), u32::MAX);
    w.coins[0].outpoint = raw.clone();
    let mut app = on_coins(w);
    press(&mut app, Key::Space);
    for scale in [1.0, 2.0] {
        app.set_theme(ofw_ui::Theme::light().with_text_scale(scale));
        app.resize(ofw_app::MIN_SIZE, 2.0);
        let node = node(&app, Role::Text, "Selected outpoint");
        check_identifier(node, &raw);
    }
    inspect(&mut app, &raw);
}

fn check_identifier(node: A11yNode, raw: &str) {
    let info = node.text.unwrap();
    assert!(node.states.contains(States::READ_ONLY));
    assert_eq!(info.value, raw);
    assert_eq!(info.char_bounds.len(), raw.len());
    assert!(info.char_bounds.iter().any(|c| c.is_empty()));
    assert!(info.char_bounds[64..]
        .iter()
        .all(|r| !r.is_empty() && r.right() <= node.bounds.right()));
}
fn inspect(app: &mut App, raw: &str) {
    press(app, Key::Tab);
    press(app, Key::Tab);
    let id = node(app, Role::Button, "ID").id;
    assert_eq!(app.focus(), Some(id));
    press(app, Key::Enter);
    node(app, Role::Dialog, "Selected outpoint");
    assert_eq!(page(app, "Sanitized text"), raw);
    press(app, Key::Escape);
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn invalid_selected_outpoints_never_enter_the_inspector() {
    let mut w = fixtures::normal();
    w.coins[0].outpoint = "malformed".repeat(250);
    let mut app = on_coins(w);
    press(&mut app, Key::Space);
    open(&mut app, "ID");
    assert_eq!(page(&app, "Sanitized text"), "Invalid outpoint");
    assert!(!app.a11y_snapshot().to_json().contains("malformed"));
}
#[test]
fn output_details_offer_the_same_code_point_view() {
    let mut app = on_coins(fixtures::normal());
    press(&mut app, Key::Space);
    open(&mut app, "ID");
    open(&mut app, "Code points");
    assert!(page(&app, "Code points").contains("U+003A"));
}
fn long_names() -> WalletSnapshot {
    let mut w = fixtures::normal();
    w.name = "W".repeat(300);
    w.sync.backend = format!("{}\u{202e}end", "W".repeat(1200));
    for (index, s) in w.signers.iter_mut().enumerate() {
        s.name = format!("{}\u{202e} #{index}", "M".repeat(1200));
    }
    w
}
#[test]
fn status_exposes_distinct_complete_names_from_keyboard_and_accessibility() {
    let mut app = wallet(long_names());
    app.set_theme(ofw_ui::Theme::light().with_text_scale(2.0));
    app.resize(ofw_app::MIN_SIZE, 1.0);
    let status = node(&app, Role::StatusBar, "Wallet status").id;
    act(&mut app, status, A11yAction::Focus);
    press(&mut app, Key::Enter);
    node(&app, Role::Dialog, "Wallet status");
    open(&mut app, "Backend");
    open(&mut app, "Next");
    assert!(page(&app, "Sanitized text").ends_with("[U+202E RLO]end"));
    open(&mut app, "Code points");
    assert!(page(&app, "Code points").starts_with("U+0057"));
    press(&mut app, Key::Escape);
    assert_eq!(app.focus(), Some(status));
    for index in [0, 1] {
        act(&mut app, status, A11yAction::Press);
        open(&mut app, &format!("Signer {}", index + 1));
        open(&mut app, "Next");
        assert!(page(&app, "Sanitized text").ends_with(&format!("[U+202E RLO] #{index}")));
        open(&mut app, "Done");
        assert_eq!(app.focus(), Some(status));
    }
}
#[test]
fn long_backend_leaves_a_full_coin_row_and_the_payment_code() {
    for scale in [1.0, 1.2, 1.25, 1.4, 1.5, 2.0] {
        let mut app = wallet(long_names());
        app.set_theme(ofw_ui::Theme::light().with_text_scale(scale));
        app.resize(ofw_app::MIN_SIZE, 2.0);
        open(&mut app, COINS);
        let table = super::keys::table(app.root()).unwrap();
        let bounds = node(&app, Role::Table, "Coins").bounds;
        assert!(
            bounds.h >= table.row_height() + table.header_height(),
            "{scale} {bounds:?}"
        );
        open(&mut app, "Receive");
        let id = node(&app, Role::Row, "Row 1").id;
        act(&mut app, id, A11yAction::Press);
        let area = node(&app, Role::Main, "Receive").bounds;
        let code = app
            .a11y_snapshot()
            .nodes
            .into_iter()
            .find(|n| n.role == Role::Image)
            .unwrap()
            .bounds;
        assert!(
            code.y >= area.y && code.bottom() <= area.bottom(),
            "{scale} {code:?} {area:?}"
        );
    }
}
