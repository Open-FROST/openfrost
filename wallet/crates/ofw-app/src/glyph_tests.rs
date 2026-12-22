use super::*;
use ofw_ui::{App, Fonts, States, Theme};

fn check(app: &App, value: &str, scale: f32) {
    let text = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find_map(|node| node.text)
        .unwrap();
    let fonts = Fonts::bundled();
    let face = fonts.for_style(TextStyle::Mono);
    let pt = Theme::light()
        .with_text_scale(scale)
        .font_size(TextStyle::Mono);
    assert_eq!(text.char_bounds.len(), value.len());
    let mut previous = Rect::ZERO;
    for (c, rect) in value.chars().zip(text.char_bounds) {
        if rect.is_empty() {
            continue;
        }
        let width = face.advance(face.glyph(c)) * pt / f32::from(face.units_per_em());
        assert!(rect.w + 0.001 >= width, "{c} {rect:?} needs {width}");
        if rect.y == previous.y {
            assert!(rect.x + 0.001 >= previous.right());
        }
        previous = rect;
    }
}
#[test]
fn every_fixture_has_room_for_adjacent_wide_letters() {
    let mut app = App::new(Box::new(ReceivingAddress::new("mm")), Theme::light());
    for scale in [1.0, 2.0] {
        app.resize(Size::new(560.0, 300.0), scale);
        app.set_theme(Theme::light().with_text_scale(scale));
        for raw in include_str!("signet.txt").split_ascii_whitespace() {
            let _ = app.set_root(Box::new(ReceivingAddress::new(raw)));
            check(&app, raw, scale);
        }
    }
}
#[test]
fn address_is_read_only() {
    let mut app = App::new(Box::new(ReceivingAddress::new("mm")), Theme::light());
    app.resize(Size::new(560.0, 300.0), 1.0);
    assert!(app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Text && n.states.contains(States::READ_ONLY)));
}
#[test]
fn outpoint_letters_and_index_fit() {
    let raw = format!("{}:444444444", "D".repeat(64));
    let mut app = App::new(
        Box::new(crate::outpoint::Outpoint::new(&raw)),
        Theme::light(),
    );
    for scale in [1.0, 2.0] {
        app.set_theme(Theme::light().with_text_scale(scale));
        app.resize(Size::new(340.0, 70.0), scale);
        check(&app, &raw, scale);
    }
}
