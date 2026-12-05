//! These tests hold modal input isolation. While a modal is open, Escape and pointer events reach
//! only the widgets inside it and their ancestors.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{EscHandler, ModalCard, ModalOverlay, PointerProbe, TestButton};
use ofw_ui::{App, Column, Event, Key, Mods, MouseButton, NodeId, Point, Size, Theme};

fn press(at: Point) -> Event {
    Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

fn release(at: Point) -> Event {
    Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    }
}

/// `Scene` stacks a background pointer probe above a card that turns modal while `open` is set.
struct Scene {
    app: App,
    points: Rc<RefCell<Vec<Point>>>,
    open: Rc<RefCell<bool>>,
    clicks: Rc<RefCell<usize>>,
}

fn probe_and_card(open: bool) -> Scene {
    let points = Rc::new(RefCell::new(Vec::new()));
    let open = Rc::new(RefCell::new(open));
    let clicks = Rc::new(RefCell::new(0));
    let root = Column::new()
        .push(PointerProbe::new(
            NodeId::next(),
            Size::new(80.0, 32.0),
            points.clone(),
        ))
        .push(ModalCard::new(NodeId::next(), open.clone(), clicks.clone()));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    Scene {
        app,
        points,
        open,
        clicks,
    }
}

#[test]
fn escape_reaches_no_background_handler_when_no_widget_owns_the_modal_node() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let background = EscHandler::new(
        NodeId::next(),
        "background",
        true,
        log.clone(),
        TestButton::new(
            NodeId::next(),
            "Send",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ),
    );
    let overlay = ModalOverlay::new(
        NodeId::next(),
        NodeId::next(),
        Rc::new(RefCell::new(true)),
        background,
        Column::new(),
    );
    let mut app = App::new(Box::new(overlay), Theme::light());
    app.resize(Size::new(240.0, 160.0), 1.0);
    app.handle(Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    });
    assert!(log.borrow().is_empty(), "the background handler ran");
}

#[test]
fn clicks_outside_an_open_modal_never_reach_the_background() {
    let mut scene = probe_and_card(true);
    scene.app.handle(press(Point::new(10.0, 10.0)));
    assert!(
        scene.points.borrow().is_empty(),
        "the background widget got the click"
    );
    scene.app.handle(press(Point::new(10.0, 50.0)));
    assert_eq!(*scene.clicks.borrow(), 1);
}

#[test]
fn a_modal_that_opens_mid_drag_cuts_off_the_captured_background_widget() {
    let mut scene = probe_and_card(false);
    scene.app.handle(press(Point::new(10.0, 10.0)));
    assert_eq!(scene.points.borrow().len(), 1);

    *scene.open.borrow_mut() = true;
    let _ = scene.app.update_root(|_, _| ());
    scene.app.handle(Event::MouseMove {
        at: Point::new(20.0, 20.0),
        mods: Mods::NONE,
    });
    scene.app.handle(release(Point::new(20.0, 20.0)));
    assert_eq!(
        scene.points.borrow().len(),
        1,
        "the captured background widget got input"
    );
}
