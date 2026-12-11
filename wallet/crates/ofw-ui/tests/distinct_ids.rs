//! These tests verify that two widgets whose ids resolve to one live id lock the window, that an
//! offset-zero wrapper's hidden first field cannot take its slot in `build_child`, `dispatch_child`
//! or `paint_child`, and that caught child panics restore `EventCx` and `PaintCx`.

mod publisher_support;

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, Announcement, App, AppEffect, Event, EventCx,
    Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx, Point, Rect,
    Role, Size, States, Theme, Widget,
};
use publisher_support::{node, PART_SIZE};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    PlaceInner,
    ForwardInner,
    CatchPanic,
}

struct Field {
    id: NodeId,
    heard: Rc<Cell<usize>>,
    painted_focus: Rc<Cell<bool>>,
}

#[repr(C)]
struct Wrapper {
    inner: Field,
    open: bool,
    mode: Mode,
    built: Rc<Cell<usize>>,
    heard: Rc<Cell<usize>>,
}

struct Host {
    id: NodeId,
    wrapper: Wrapper,
    paint_origin_after_panic: Rc<Cell<Option<Point>>>,
}

macro_rules! widget_body {
    () => {
        fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
            PART_SIZE
        }
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl Widget for Field {
    widget_body!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.painted_focus.set(cx.is_focused(self.id));
    }
    fn event(&mut self, cx: &mut EventCx, _: &Event) -> Handled {
        self.heard.set(self.heard.get() + 1);
        cx.set_clipboard(self, "secret".into());
        cx.announce(self, Announcement::polite("leaked"));
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.id, Role::SecureTextField, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(field))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Wrapper {
    widget_body!();
    fn id(&self) -> NodeId {
        self.inner.id
    }
    fn paint(&self, _: &mut PaintCx) {
        assert!(self.mode != Mode::CatchPanic, "child paint panic");
    }
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        assert!(self.mode != Mode::CatchPanic, "child event panic");
        self.heard.set(self.heard.get() + 1);
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        self.mode == Mode::ForwardInner
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.built.set(self.built.get() + 1);
        if self.mode == Mode::PlaceInner {
            return None;
        }
        let mut btn = node(self.inner.id, Role::Button, b);
        btn.states = States::FOCUSABLE;
        Some(b.add_leaf(btn))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        if self.open {
            vec![&self.inner]
        } else {
            Vec::new()
        }
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.open {
            vec![&mut self.inner]
        } else {
            Vec::new()
        }
    }
}

impl Widget for Host {
    widget_body!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn paint(&self, cx: &mut PaintCx) {
        let rect = Rect::new(40.0, 50.0, PART_SIZE.w, PART_SIZE.h);
        match self.wrapper.mode {
            Mode::PlaceInner => {}
            Mode::ForwardInner => cx.paint_child(rect, &self.wrapper.inner),
            Mode::CatchPanic => {
                let _ = catch_unwind(AssertUnwindSafe(|| cx.paint_child(rect, &self.wrapper)));
                self.paint_origin_after_panic.set(Some(cx.origin()));
            }
        }
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let rect = Rect::new(40.0, 50.0, PART_SIZE.w, PART_SIZE.h);
        match self.wrapper.mode {
            Mode::PlaceInner => Handled::No,
            Mode::ForwardInner => cx.dispatch_child(rect, &mut self.wrapper.inner, ev),
            Mode::CatchPanic => {
                let run = AssertUnwindSafe(|| cx.dispatch_child(rect, &mut self.wrapper, ev));
                let _ = catch_unwind(run);
                let items = vec![MenuEntry::Separator];
                cx.show_menu(self, MenuSpec { items }, Point::ZERO);
                Handled::Yes
            }
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        match self.wrapper.mode {
            Mode::PlaceInner => b.build_child(&self.wrapper.inner),
            Mode::ForwardInner | Mode::CatchPanic => b.build_child(&self.wrapper),
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.wrapper]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.wrapper]
    }
}

struct Ears {
    id: NodeId,
    host_id: NodeId,
    field: Rc<Cell<usize>>,
    wrapper: Rc<Cell<usize>>,
    built: Rc<Cell<usize>>,
    painted_focus: Rc<Cell<bool>>,
    paint_origin: Rc<Cell<Option<Point>>>,
}

fn mount(open: bool, mode: Mode) -> (App, Ears) {
    let (id, host_id) = (NodeId::next(), NodeId::next());
    let (field, wrapper) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (built, painted_focus) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
    let paint_origin = Rc::new(Cell::new(None));
    let inner = Field {
        id,
        heard: field.clone(),
        painted_focus: painted_focus.clone(),
    };
    let wrap = Wrapper {
        inner,
        open,
        mode,
        built: built.clone(),
        heard: wrapper.clone(),
    };
    let host = Host {
        id: host_id,
        wrapper: wrap,
        paint_origin_after_panic: paint_origin.clone(),
    };
    let ears = Ears {
        id,
        host_id,
        field,
        wrapper,
        built,
        painted_focus,
        paint_origin,
    };
    (App::new(Box::new(host), Theme::light()), ears)
}

fn click_wrapper() -> Event {
    Event::MouseDown {
        at: Point::new(45.0, 55.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

fn type_s(app: &mut App, id: NodeId) {
    let _ = app.set_focus(Some(id));
    let _ = app.handle(Event::Key {
        key: Key::Char('s'),
        mods: Mods::NONE,
        down: true,
    });
}

#[test]
fn a_wrapper_and_its_field_on_one_id_lock_the_window_when_the_field_is_placed() {
    let (mut app, ears) = mount(true, Mode::PlaceInner);
    let locked = app.is_locked();
    type_s(&mut app, ears.id);
    assert_eq!(ears.wrapper.get(), 0);
    assert!(locked, "the wrapper and its field share an id");
}

#[test]
fn a_cancel_under_that_lock_reaches_the_field_and_not_the_wrapper() {
    let (mut app, ears) = mount(true, Mode::PlaceInner);
    assert!(app.is_locked(), "the wrapper and its field share an id");
    let _ = app.cancel_composition(ears.id);
    assert_eq!(ears.wrapper.get(), 0, "the wrapper got the field's cancel");
    assert_eq!(ears.field.get(), 1, "the field missed its cancel");
}

#[test]
fn placing_a_closed_wrappers_hidden_field_builds_the_wrapper_and_not_the_field() {
    let (mut app, ears) = mount(false, Mode::PlaceInner);
    assert_eq!(ears.built.get(), 1);
    assert!(app.a11y_snapshot().node(ears.id).is_none());
    type_s(&mut app, ears.id);
    assert_eq!(ears.wrapper.get(), 0);
    assert_eq!(ears.field.get(), 0);
}

#[test]
fn dispatching_or_painting_a_closed_wrappers_hidden_offset_zero_field_does_nothing() {
    let (mut app, ears) = mount(false, Mode::ForwardInner);
    assert!(!app.is_locked() && app.set_focus(Some(ears.id)).0);
    let _ = app.render();
    let fx = app.handle(click_wrapper());
    let leaked = |e: &AppEffect| matches!(e, AppEffect::Clipboard(_) | AppEffect::Announce(_));
    assert_eq!(ears.field.get(), 0, "hidden field heard event");
    assert!(!fx.iter().any(leaked), "hidden field emitted effect");
    assert!(!ears.painted_focus.get(), "hidden field painted focus");
}

#[test]
fn caught_child_panic_restores_event_and_paint_context() {
    let (mut app, ears) = mount(false, Mode::CatchPanic);
    assert!(!app.is_locked());
    let _ = app.render();
    assert_eq!(ears.paint_origin.get(), Some(Point::ZERO));
    let fx = app.handle(click_wrapper());
    let menu = fx.iter().find_map(|e| match e {
        AppEffect::ShowMenu { opener, at, .. } => Some((*opener, *at)),
        _ => None,
    });
    assert_eq!(menu, Some((Some(ears.host_id), Point::ZERO)));
}
