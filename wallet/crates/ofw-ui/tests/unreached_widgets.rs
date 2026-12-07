//! These tests verify that a clipboard write from a widget the published build has no record of
//! drops. A container that catches a child's build panic leaves the widgets below the panic
//! unbuilt, so no secure check saw them. The check that widget ids are distinct walks the whole
//! tree, so an unbuilt widget on a built sibling's id still locks the window.

mod publisher_support;

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx, Point, Rect, Size,
    Theme, Widget,
};
use publisher_support::{plain, writes_clipboard, Plain, Shared, PART_SIZE, SECRET};

/// `Panicker` panics in its build while `armed` holds, and publishes nothing otherwise.
struct Panicker {
    id: NodeId,
    armed: Rc<Cell<bool>>,
}

/// `Catcher` places `inner` and catches a panic from its build. It lays out `inner` and hands it
/// every event.
struct Catcher {
    id: NodeId,
    inner: Column,
}

/// `INNER` is the size of the column a `Catcher` holds: three parts, one above the other.
const INNER: Size = Size::new(PART_SIZE.w, PART_SIZE.h * 3.0);

macro_rules! quiet_widget {
    () => {
        fn paint(&self, _cx: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl Widget for Panicker {
    quiet_widget!();
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn id(&self) -> NodeId {
        self.id
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        assert!(!self.armed.get(), "the panicker panics in its build");
        None
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Catcher {
    quiet_widget!();
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.inner.layout(cx, max)
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let rect = Rect::new(0.0, 0.0, INNER.w, INNER.h);
        cx.dispatch_child(rect, &mut self.inner, ev)
    }
    fn id(&self) -> NodeId {
        self.id
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let placed = catch_unwind(AssertUnwindSafe(|| b.build_child(&self.inner)));
        placed.ok().flatten()
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.inner]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.inner]
    }
}

/// `caught` mounts a catcher over a panicker and a plain field beside it, arms the panicker as
/// `armed` says and queues `effect` on the field. It gives what the next update returns.
fn caught(armed: bool, effect: AppEffect) -> Vec<AppEffect> {
    let armed_now = Rc::new(Cell::new(false));
    let panicker = Panicker {
        id: NodeId::next(),
        armed: armed_now.clone(),
    };
    let decoy = plain(false);
    let queued: Shared<Vec<AppEffect>> = decoy.queued.clone();
    let catcher = Catcher {
        id: NodeId::next(),
        inner: Column::new().push(panicker).push(decoy),
    };
    let mut app = App::new(Box::new(catcher), Theme::light());
    armed_now.set(armed);
    queued.borrow_mut().push(effect);
    app.update_root(|_, _| ())
}

/// `menu` is a context menu that names no opener.
fn menu() -> AppEffect {
    AppEffect::ShowMenu {
        opener: None,
        spec: MenuSpec {
            items: vec![MenuEntry::Separator],
        },
        at: Point::ZERO,
    }
}

fn shows_menu(effects: &[AppEffect]) -> bool {
    let shown = |effect: &AppEffect| matches!(effect, AppEffect::ShowMenu { .. });
    effects.iter().any(shown)
}

fn secret() -> AppEffect {
    AppEffect::Clipboard(SECRET.into())
}

#[test]
fn a_write_from_a_widget_the_build_never_reached_drops() {
    assert!(
        !writes_clipboard(&caught(true, secret())),
        "an unbuilt widget wrote"
    );
}

#[test]
fn a_write_from_the_same_widget_passes_once_the_build_reaches_it() {
    let effects = caught(false, secret());
    assert!(writes_clipboard(&effects), "a built widget's write dropped");
}

#[test]
fn a_menu_from_a_widget_the_build_never_reached_drops() {
    assert!(
        !shows_menu(&caught(true, menu())),
        "an unbuilt widget opened a menu"
    );
}

#[test]
fn a_menu_from_the_same_widget_shows_once_the_build_reaches_it() {
    assert!(
        shows_menu(&caught(false, menu())),
        "a built widget's menu dropped"
    );
}

/// `twins` mounts a catcher over a plain field, a panicker that panics in every build, and an
/// unbuilt field that answers the first field's id and writes a secret on every event. It gives
/// the app and the unbuilt field's queue.
fn twins() -> (App, Shared<Vec<AppEffect>>) {
    let id = NodeId::next();
    let panicker = Panicker {
        id: NodeId::next(),
        armed: Rc::new(Cell::new(true)),
    };
    let unbuilt = Plain { id, ..plain(true) };
    let queued = unbuilt.queued.clone();
    let inner = Column::new()
        .push(Plain { id, ..plain(false) })
        .push(panicker)
        .push(unbuilt);
    let catcher = Catcher {
        id: NodeId::next(),
        inner,
    };
    let mut app = App::new(Box::new(catcher), Theme::light());
    app.resize(Size::new(200.0, 240.0), 1.0);
    (app, queued)
}

#[test]
fn an_unbuilt_widget_on_a_built_siblings_id_locks_the_window_and_writes_nothing() {
    let (mut app, _) = twins();
    let locked = app.is_locked();
    let fx = app.handle(Event::MouseDown {
        at: Point::new(10.0, PART_SIZE.h * 2.5),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert!(!writes_clipboard(&fx), "the unbuilt twin wrote");
    assert!(locked, "two widgets on one id published");
}

#[test]
fn a_menu_from_an_unbuilt_widget_on_a_built_siblings_id_drops() {
    let (mut app, queued) = twins();
    queued.borrow_mut().push(menu());
    assert!(
        !shows_menu(&app.update_root(|_, _| ())),
        "the unbuilt twin opened a menu"
    );
}
