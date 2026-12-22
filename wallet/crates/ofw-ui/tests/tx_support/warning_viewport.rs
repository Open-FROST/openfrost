//! Scrolling can leave a fraction of a line at either viewport edge.

use super::diagram::{diagram_app, model};
use ofw_ui::{App, Event, Point, Rect, Size, Theme, TxDiagram};

const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 80.0;

fn warning_at(scale: f32, position: impl FnOnce(Rect) -> f32) -> (App, usize) {
    let warning = "W".repeat(170);
    let tx = TxDiagram::new(model(1, 1, &[&warning]));
    let (mut app, _) = diagram_app(tx, Theme::light(), Size::new(WIDTH, 800.0));
    let (y, next) = {
        let snap = app.a11y_snapshot();
        let node = snap
            .nodes
            .iter()
            .find(|n| n.name == "Transaction warning")
            .unwrap();
        let cells = &node.text.as_ref().unwrap().char_bounds;
        let next = cells.iter().position(|r| r.y > cells[0].y).unwrap();
        (position(cells[0]), next)
    };
    app.resize(Size::new(WIDTH, HEIGHT), scale);
    let _ = app.handle(Event::Scroll {
        at: Point::new(WIDTH / 2.0, HEIGHT / 2.0),
        dx: 0.0,
        dy: y,
    });
    app.a11y_snapshot().validate().unwrap();
    (app, next)
}

#[test]
fn a_warning_entering_at_the_bottom_needs_one_device_pixel() {
    for (scale, visible) in [(1.0, false), (2.0, true)] {
        let (app, next) = warning_at(scale, |line| line.y - HEIGHT + 0.3);
        let snap = app.a11y_snapshot();
        let node = snap
            .nodes
            .iter()
            .find(|n| n.name == "Transaction warning")
            .unwrap();
        let info = node.text.as_ref().unwrap();
        assert_eq!(info.value, "W".repeat(170));
        assert_eq!(info.char_bounds.len(), info.scalar_len());
        assert_eq!(!node.bounds.is_empty(), visible);
        assert_eq!(!info.char_bounds[0].is_empty(), visible);
        assert!(info.char_bounds[next..].iter().all(|r| r.is_empty()));
    }
}

#[test]
fn a_warning_leaving_at_the_top_keeps_the_next_line_in_place() {
    for (scale, visible) in [(1.0, false), (2.0, true)] {
        let (app, next) = warning_at(scale, |line| line.bottom() - 0.3);
        let snap = app.a11y_snapshot();
        let node = snap
            .nodes
            .iter()
            .find(|n| n.name == "Transaction warning")
            .unwrap();
        let info = node.text.as_ref().unwrap();
        let cells = &info.char_bounds;
        assert_eq!(!cells[0].is_empty(), visible);
        assert!(!cells[next].is_empty());
        assert!((cells[next].y - 0.3).abs() < 0.01);
        assert_eq!(info.value, "W".repeat(170));
    }
}
