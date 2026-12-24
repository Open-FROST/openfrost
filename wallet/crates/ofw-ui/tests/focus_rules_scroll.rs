#![forbid(unsafe_code)]

pub mod focus_support;
use focus_support::*;
use ofw_ui::A11yEvent::*;
use ofw_ui::{App, Button, Dialog, Event, NodeId, Point, Size, Theme};

const ROWS: usize = 8;

fn close(top: &mut Dialog) {
    let _ = top.close();
}

fn scrolled(top: Dialog) -> App {
    let mut app = App::new(Box::new(top), Theme::light().with_text_scale(2.0));
    app.resize(Size::new(400.0, 220.0), 1.0);
    let _ = app.handle(Event::Scroll {
        dx: 0.0,
        dy: 96.0,
        at: Point::new(200.0, 110.0),
    });
    let _ = app.take_a11y_events();
    app
}

/// S-001. Opening a lower dialog must leave the upper wheel position alone.
#[test]
fn covered_open_preserves_wheel_until_uncover() {
    let [lower, heading, ok, upper, title] = std::array::from_fn(|_| NodeId::next());
    let rows: [_; ROWS] = std::array::from_fn(|_| NodeId::next());
    let id = NodeId::next();
    let bg = dialog(Button::new("Open").with_id(id), lower, heading, &[ok]);
    let mut top = dialog(bg, upper, title, &rows);
    let _ = top.open_from(Some(id));
    let mut app = scrolled(top);
    let offset = get::<Dialog>(app.root()).scroll_offset();
    assert!(offset > 0.0);
    update(&mut app, |top: &mut Dialog| {
        let _ = cast::<Dialog>(top.background_mut()).open_from(None);
    });
    check(
        &mut app,
        Some(rows[0]),
        &[Created(lower), Created(heading), Created(ok)],
    );
    assert_eq!(get::<Dialog>(app.root()).scroll_offset(), offset);
    update(&mut app, close);
    let mut events = vec![Destroyed(upper), Destroyed(title)];
    events.extend(rows.map(Destroyed));
    events.extend([
        StateChanged(lower),
        StateChanged(heading),
        StateChanged(ok),
        FocusChanged(ok),
    ]);
    check(&mut app, Some(ok), &events);
}
