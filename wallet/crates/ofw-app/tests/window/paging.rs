use super::*;
use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{Button, Column, MouseButton, Point, Size, Theme};

fn round_trip(app: &mut App) {
    round_trip_by(app, 1.0)
}
fn round_trip_by(app: &mut App, minimum: f32) {
    let id = app.focus().unwrap();
    let top = |app: &App| app.a11y_snapshot().node(id).unwrap().bounds.y;
    let before = top(app);
    press(app, Key::PageDown);
    let after = top(app);
    assert!(after < before - minimum, "{before} to {after}");
    app.handle(Event::Key {
        key: Key::PageDown,
        mods: Mods::NONE,
        down: false,
    });
    assert_eq!(top(app), after);
    press(app, Key::PageUp);
    assert!(top(app) > after + minimum);
    assert_eq!(app.focus(), Some(id));
}
#[test]
fn sheet_keeps_page_scroll() {
    for step in 155..=200 {
        let mut w = fixtures::empty();
        w.name = "a".repeat(12000);
        let mut app = wallet(w);
        app.set_theme(Theme::light().with_text_scale(step as f32 / 100.0));
        app.resize(ofw_app::MIN_SIZE, 1.0);
        open(&mut app, "Name");
        press(&mut app, Key::Tab);
        round_trip_by(&mut app, 100.0);
    }
}
#[test]
fn pane_keeps_page_scroll() {
    for step in [125, 140, 150, 180, 200] {
        let scale = step as f32 / 100.0;
        let mut app = wallet(fixtures::normal());
        app.set_theme(Theme::light().with_text_scale(scale));
        app.resize(ofw_app::MIN_SIZE, 1.0);
        open(&mut app, "Receive");
        let row = node(&app, Role::Row, "Row 1").id;
        act(&mut app, row, A11yAction::Select);
        open(&mut app, "Reopen request");
        round_trip(&mut app);
    }
}
#[test]
fn clipped_button_cannot_be_pressed() {
    let hit = std::rc::Rc::new(std::cell::Cell::new(false));
    let clicked = hit.clone();
    let mut body = Column::new().push(Button::new("First").on_press(move |_, _| clicked.set(true)));
    for _ in 0..6 {
        body = body.push(Button::new("More"));
    }
    let mut app = App::new(Box::new(ScrollPane::new(body, 300.0)), Theme::light());
    app.resize(Size::new(160.0, 100.0), 1.0);
    app.handle(Event::Scroll {
        at: Point::new(10.0, 10.0),
        dx: 0.0,
        dy: 15.0,
    });
    let at = Point::new(10.0, -5.0);
    assert!(node(&app, Role::Button, "First").bounds.contains(at));
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    assert!(!hit.get());
}

#[test]
fn fractional_offset_keeps_the_requested_page() {
    let mut body = Column::new()
        .gap(1.1)
        .push(Button::new("Start"))
        .push(Button::new("Second"));
    for _ in 0..14 {
        body = body.push(Button::new("More"));
    }
    let mut app = App::new(
        Box::new(ScrollPane::new(body, 1000.0)),
        Theme::light().with_text_scale(1.3),
    );
    app.resize(Size::new(160.0, 280.0), 1.0);
    let id = node(&app, Role::Button, "Second").id;
    act(&mut app, id, A11yAction::Focus);
    round_trip_by(&mut app, 230.0);
}
