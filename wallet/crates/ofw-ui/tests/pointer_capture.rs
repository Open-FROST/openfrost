//! These tests hold pointer capture. A capture sends each later move and the release to its
//! widget, and it ends for good once its widget leaves the tree.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::PointerProbe;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Column, Event, EventCx, Handled, LayoutCx,
    Mods, MouseButton, NodeId, PaintCx, Point, Rect, Size, Theme, Widget,
};

/// `MIN_WIDTH` is the narrowest width at which `Responsive` shows its child.
const MIN_WIDTH: f32 = 100.0;

/// `Responsive` shows its child only while it gets `MIN_WIDTH` points or more, the way a window
/// drops a side panel when it narrows.
struct Responsive {
    id: NodeId,
    wide: bool,
    child: Box<dyn Widget>,
}

impl Widget for Responsive {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.wide = max.w >= MIN_WIDTH;
        if self.wide {
            let _ = self.child.layout(cx, max);
        }
        max
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !self.wide {
            return Handled::No;
        }
        // The child sits at the origin, and its column hit-tests the point.
        cx.dispatch_child(Rect::ZERO, self.child.as_mut(), ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.wide.then(|| self.child.build_a11y(b)).flatten()
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.wide
            .then_some(self.child.as_ref())
            .into_iter()
            .collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        let child: &mut dyn Widget = self.child.as_mut();
        self.wide.then_some(child).into_iter().collect()
    }
}

fn press(at: Point, button: MouseButton) -> Event {
    Event::MouseDown {
        at,
        button,
        mods: Mods::NONE,
        clicks: 1,
    }
}

fn release(at: Point, button: MouseButton) -> Event {
    Event::MouseUp {
        at,
        button,
        mods: Mods::NONE,
    }
}

fn move_to(at: Point) -> Event {
    Event::MouseMove {
        at,
        mods: Mods::NONE,
    }
}

#[test]
fn a_capture_ends_when_a_resize_drops_its_widget_even_if_the_widget_returns() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(80.0, 32.0), points.clone());
    let root = Responsive {
        id: NodeId::next(),
        wide: true,
        child: Box::new(Column::new().push(probe)),
    };
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let (on_probe, away) = (Point::new(10.0, 10.0), Point::new(150.0, 90.0));
    app.handle(press(on_probe, MouseButton::Left));
    app.resize(Size::new(80.0, 120.0), 1.0);
    app.resize(Size::new(200.0, 120.0), 1.0);
    app.handle(move_to(away));
    app.handle(release(away, MouseButton::Left));
    assert_eq!(
        points.borrow().len(),
        1,
        "the returning widget got the old drag"
    );
    app.handle(press(on_probe, MouseButton::Left));
    assert_eq!(
        points.borrow().len(),
        2,
        "hit testing resumes after the release"
    );
}
