//! These tests verify that unbuilt widgets with stray secure stops lock the window, that widgets
//! left uncompleted by a caught build panic drop clipboard writes and menus and take no keys, and
//! that a plain widget leaving the tree on click still writes to the clipboard.

mod publisher_support;

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx, Point, Rect, Role,
    Size, States, Theme, Widget,
};
use publisher_support::{
    escape, field, node, plain, queue_secret, shared, writes_clipboard, Shared, Slot, PART_SIZE,
    SECRET,
};

struct Panicker {
    id: NodeId,
    armed: Rc<Cell<bool>>,
    heard: Rc<Cell<usize>>,
    queued: Shared<Vec<AppEffect>>,
}

struct Host {
    id: NodeId,
    catch: bool,
    open: Rc<Cell<bool>>,
    child: Box<dyn Widget>,
}

enum Trigger {
    StrayStop(NodeId),
    TurnSecure,
    CloseHost(Rc<Cell<bool>>),
}

struct ProbeField {
    id: NodeId,
    armed: Rc<Cell<bool>>,
    trigger: Trigger,
    active: bool,
}

macro_rules! leaf_stub {
    () => {
        fn id(&self) -> NodeId {
            self.id
        }
        fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
        fn children(&self) -> Vec<&dyn Widget> {
            Vec::new()
        }
        fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
            Vec::new()
        }
    };
}

impl Widget for Panicker {
    leaf_stub!();
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        self.heard.set(self.heard.get() + 1);
        Handled::Yes
    }
    fn build_a11y(&self, _: &mut A11yBuilder) -> Option<NodeId> {
        assert!(!self.armed.get(), "panicker unwound before add_leaf");
        None
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
}

impl Widget for Host {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !self.open.get() {
            return Handled::No;
        }
        let rect = Rect::new(0.0, 0.0, PART_SIZE.w, PART_SIZE.h * 2.0);
        cx.dispatch_child(rect, self.child.as_mut(), ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !self.open.get() {
            return None;
        }
        if self.catch {
            let run = AssertUnwindSafe(|| b.build_child(self.child.as_ref()));
            catch_unwind(run).ok().flatten()
        } else {
            b.build_child(self.child.as_ref())
        }
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        if self.open.get() {
            vec![self.child.as_ref()]
        } else {
            Vec::new()
        }
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.open.get() {
            vec![self.child.as_mut()]
        } else {
            Vec::new()
        }
    }
}

impl Widget for ProbeField {
    leaf_stub!();
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !matches!(ev, Event::MouseDown { .. }) {
            return Handled::No;
        }
        self.active = true;
        cx.set_clipboard(self, SECRET.into());
        match &self.trigger {
            Trigger::CloseHost(open) => open.set(false),
            Trigger::StrayStop(_) => self.armed.set(true),
            Trigger::TurnSecure => {
                self.armed.set(true);
                let items = vec![MenuEntry::Separator];
                cx.show_menu(self, MenuSpec { items }, Point::ZERO);
            }
        }
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        match (&self.trigger, self.active) {
            (Trigger::StrayStop(target), true) => vec![*target],
            _ => Vec::new(),
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let role = match (&self.trigger, self.active) {
            (Trigger::TurnSecure, true) => Role::SecureTextField,
            (Trigger::CloseHost(_), _) => Role::Button,
            _ => Role::TextField,
        };
        let mut field = node(self.id, role, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(field))
    }
}

fn panicker(armed: Rc<Cell<bool>>) -> Panicker {
    Panicker {
        id: NodeId::next(),
        armed,
        heard: Rc::new(Cell::new(0)),
        queued: shared(Vec::new()),
    }
}

fn host(catch: bool, open: Rc<Cell<bool>>, child: impl Widget + 'static) -> Host {
    Host {
        id: NodeId::next(),
        catch,
        open,
        child: Box::new(child),
    }
}

fn click_at(y: f32) -> Event {
    Event::MouseDown {
        at: Point::new(10.0, y),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

fn mount_catcher(with_pin: bool) -> (App, f32) {
    let (quiet, armed) = (plain(false), Rc::new(Cell::new(false)));
    let focus = quiet.id;
    let mut root = Column::new().push(quiet);
    let trigger = if with_pin {
        let pin = field(Slot::Own);
        let sec_id = pin.id;
        root = root.push(pin);
        Trigger::StrayStop(sec_id)
    } else {
        Trigger::TurnSecure
    };
    let probe = ProbeField {
        id: NodeId::next(),
        armed: armed.clone(),
        trigger,
        active: false,
    };
    let inner = Column::new().push(panicker(armed)).push(probe);
    let catcher = host(true, Rc::new(Cell::new(true)), inner);
    let mut app = App::new(Box::new(root.push(catcher)), Theme::light());
    app.resize(Size::new(200.0, 240.0), 1.0);
    assert!(app.set_focus(Some(focus)).0);
    (app, PART_SIZE.h * if with_pin { 3.5 } else { 2.5 })
}

#[test]
fn unbuilt_widget_with_stray_secure_stop_locks_and_drops_event_clipboard() {
    let (mut app, click_y) = mount_catcher(true);
    assert!(!app.is_locked());
    let fx = app.handle(click_at(click_y));
    assert!(app.is_locked(), "unbuilt stray secure stop failed to lock");
    assert!(!writes_clipboard(&fx), "unbuilt stray secure stop wrote");
}

#[test]
fn widget_turning_secure_before_caught_sibling_panic_drops_event_clipboard_and_menu() {
    let (mut app, click_y) = mount_catcher(false);
    let fx = app.handle(click_at(click_y));
    let has_menu = fx.iter().any(|e| matches!(e, AppEffect::ShowMenu { .. }));
    assert!(!app.is_locked());
    assert!(!writes_clipboard(&fx), "unbuilt widget wrote clipboard");
    assert!(!has_menu, "unbuilt widget opened context menu");
}

#[test]
fn widget_panicking_before_add_leaf_drops_queued_clipboard_and_takes_no_keys() {
    let child = panicker(Rc::new(Cell::new(true)));
    let (heard, queued) = (child.heard.clone(), child.queued.clone());
    let mut app = App::new(
        Box::new(host(true, Rc::new(Cell::new(true)), child)),
        Theme::light(),
    );
    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    let _ = app.handle(escape());
    assert_eq!(heard.get(), 0, "panicked widget took Escape");
}

#[test]
fn plain_button_removing_itself_on_click_still_writes_clipboard() {
    let (open, button_id) = (Rc::new(Cell::new(true)), NodeId::next());
    let button = ProbeField {
        id: button_id,
        armed: Rc::new(Cell::new(false)),
        trigger: Trigger::CloseHost(open.clone()),
        active: false,
    };
    let mut app = App::new(Box::new(host(false, open, button)), Theme::light());
    app.resize(Size::new(200.0, 100.0), 1.0);
    let fx = app.handle(click_at(PART_SIZE.h * 0.5));
    assert!(!app.is_locked());
    assert!(
        writes_clipboard(&fx),
        "copy-and-close button lost clipboard"
    );
    assert!(app.a11y_snapshot().node(button_id).is_none());
}
