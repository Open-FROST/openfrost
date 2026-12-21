#![forbid(unsafe_code)]
use ofw_ui::{App, Color, RailItem, Role, SideRail, Size, Theme};

fn rail(label: &str, reason: &str, theme: Theme) -> App {
    let rail =
        SideRail::new(vec![RailItem::new("Home"), RailItem::new(label)]).with_badge(1, reason);
    let mut app = App::new(Box::new(rail), theme);
    app.resize(Size::new(184.0, 100.0), 2.0);
    app
}

#[test]
fn badge_shares_the_name_budget_and_never_splits_tokens_or_accents() {
    let raw = "e\u{301}\u{202e}".repeat(200);
    let app = rail(
        &format!("Coins {raw}"),
        &format!("Missing {raw}"),
        Theme::light(),
    );
    let snap = app.a11y_snapshot();
    let name = &snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Button && n.name.starts_with("Coins"))
        .unwrap()
        .name;
    assert!(name.chars().count() <= 160, "{name}");
    assert!(name.contains(", Missing "));
    assert_eq!(name.matches("[label truncated").count(), 1, "{name}");
    assert!(!name.contains("e [label"));
    let clean = name
        .replace("[U+202E RLO]", "")
        .replace("[label truncated, full sanitized label available]", "");
    assert!(!clean.contains(['[', ']']));
}

#[test]
fn badge_ink_does_not_depend_on_matching_the_current_label_color() {
    let mut theme = Theme::light();
    theme.rail_text = theme.ink;
    theme.rail = Color::hex(0xffffff);
    theme.accent = Color::hex(0xaa0000);
    let mut app = rail("Coins", "Unlabelled", theme);
    let canvas = app.render();
    assert!((116..140).any(|y| (300..320).any(|x| canvas.pixel(x, y) == 0xffffffff)));
}

#[test]
fn shortened_badge_labels_leave_a_visible_gap() {
    let mut theme = Theme::light();
    theme.rail = Color::hex(0xffffff);
    let mut app = rail(&"x".repeat(80), "Missing", theme);
    let canvas = app.render();
    assert!((110..144).all(|y| (284..292).all(|x| canvas.pixel(x, y) == 0xffffffff)));
}
