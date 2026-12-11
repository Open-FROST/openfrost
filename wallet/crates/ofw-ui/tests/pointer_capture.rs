//! These tests hold pointer capture. A capture sends each later move and the release to its
//! widget. It ends at the release of the button that started the capture, when the window loses
//! focus, or for good once its widget leaves the tree.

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
        self.wide.then(|| b.build_child(&*self.child)).flatten()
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

#[test]
fn a_capture_ends_only_at_the_release_of_the_button_that_started_it() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(80.0, 32.0), points.clone());
    let mut app = App::new(Box::new(Column::new().push(probe)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let (on_probe, away) = (Point::new(10.0, 10.0), Point::new(150.0, 90.0));
    app.handle(press(on_probe, MouseButton::Left));
    app.handle(press(away, MouseButton::Right));
    app.handle(release(away, MouseButton::Right));
    app.handle(move_to(away));
    app.handle(release(away, MouseButton::Left));
    app.handle(move_to(away));
    // The probe gets the left press, the right release, the move and the left release, but the
    // last move goes by hit testing and misses the probe.
    assert_eq!(*points.borrow(), [on_probe, away, away, away]);
}

/// `Grabber` captures the pointer on a left press, lets go on a right press and counts its moves.
struct Grabber {
    id: NodeId,
    moves: Rc<RefCell<usize>>,
}

impl Widget for Grabber {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(80.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => cx.capture_pointer(self, self.id),
            Event::MouseDown {
                button: MouseButton::Right,
                ..
            } => cx.release_pointer(self),
            Event::MouseMove { .. } => *self.moves.borrow_mut() += 1,
            _ => return Handled::No,
        }
        Handled::Yes
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn an_explicit_release_ends_a_capture_while_its_button_is_down() {
    let moves = Rc::new(RefCell::new(0));
    let grabber = Grabber {
        id: NodeId::next(),
        moves: moves.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(grabber)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let (on_grabber, away) = (Point::new(10.0, 10.0), Point::new(150.0, 90.0));
    app.handle(press(on_grabber, MouseButton::Left));
    app.handle(move_to(away));
    app.handle(press(on_grabber, MouseButton::Right));
    app.handle(move_to(away));
    assert_eq!(
        *moves.borrow(),
        1,
        "the move after the release went to the grabber"
    );
}

/// `Dragger` captures the pointer only once a press of any button starts to move, the way a widget
/// waits for a drag threshold. It records each move and release it gets.
struct Dragger {
    id: NodeId,
    pressed: bool,
    points: Rc<RefCell<Vec<Point>>>,
}

impl Widget for Dragger {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(80.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::MouseDown { .. } => self.pressed = true,
            Event::MouseMove { at, .. } => {
                self.points.borrow_mut().push(at);
                if std::mem::take(&mut self.pressed) {
                    cx.capture_pointer(self, self.id);
                }
            }
            Event::MouseUp { at, .. } => self.points.borrow_mut().push(at),
            _ => return Handled::No,
        }
        Handled::Yes
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn a_capture_taken_during_a_drag_ends_at_the_release_of_the_held_button() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let dragger = Dragger {
        id: NodeId::next(),
        pressed: false,
        points: points.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(dragger)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let (on_dragger, away) = (Point::new(10.0, 10.0), Point::new(150.0, 90.0));
    app.handle(press(on_dragger, MouseButton::Left));
    app.handle(move_to(on_dragger));
    app.handle(press(away, MouseButton::Right));
    app.handle(release(away, MouseButton::Right));
    app.handle(move_to(away));
    app.handle(release(away, MouseButton::Left));
    app.handle(move_to(away));
    // The dragger gets the first move, the right release, the next move and the left release,
    // but the last move goes by hit testing and misses the dragger.
    assert_eq!(*points.borrow(), [on_dragger, away, away, away]);
}

#[test]
fn losing_window_focus_ends_a_capture_without_a_release() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(80.0, 32.0), points.clone());
    let mut app = App::new(Box::new(Column::new().push(probe)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let (on_probe, away) = (Point::new(10.0, 10.0), Point::new(150.0, 90.0));
    app.handle(press(on_probe, MouseButton::Left));
    app.handle(Event::FocusWindow(false));
    app.handle(Event::FocusWindow(true));
    app.handle(press(away, MouseButton::Right));
    app.handle(release(away, MouseButton::Right));
    app.handle(move_to(away));
    assert_eq!(
        *points.borrow(),
        [on_probe],
        "the capture outlived the lost focus"
    );
    app.handle(press(on_probe, MouseButton::Left));
    assert_eq!(points.borrow().len(), 2, "the press missed the probe");
}

#[test]
fn losing_window_focus_forgets_the_held_buttons() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let dragger = Dragger {
        id: NodeId::next(),
        pressed: false,
        points: points.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(dragger)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let (on_dragger, away) = (Point::new(10.0, 10.0), Point::new(150.0, 90.0));
    // The left release never arrives, because the window lost focus first.
    app.handle(press(on_dragger, MouseButton::Left));
    app.handle(Event::FocusWindow(false));
    app.handle(Event::FocusWindow(true));
    app.handle(press(on_dragger, MouseButton::Right));
    app.handle(move_to(on_dragger));
    app.handle(release(away, MouseButton::Right));
    app.handle(move_to(away));
    // The drag belongs to the right button alone, so its release ends the capture.
    assert_eq!(*points.borrow(), [on_dragger, away]);
}
