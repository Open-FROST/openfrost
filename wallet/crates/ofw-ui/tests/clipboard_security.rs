//! These tests verify that `App` drops clipboard effects whenever secure focus held at start or
//! end of an event, or when the emitting widget's own node is a `SecureTextField`.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx,
    Point, Rect, Role, Size, States, Theme, Widget,
};

const SECRET: &str = "correct horse battery staple";

#[derive(Clone, Copy)]
enum Mode {
    CopyAndFocus(Option<NodeId>),
    MenuAndCopy,
    ClickCopy,
}

struct ClipField {
    id: NodeId,
    role: Role,
    bounds: Rect,
    mode: Mode,
}

impl ClipField {
    fn handle_mouse(&self, cx: &mut EventCx, button: MouseButton, at: Point) -> Handled {
        let local = Rect::from_origin_size(Point::ZERO, self.bounds.size());
        match (self.mode, button) {
            (Mode::MenuAndCopy, MouseButton::Right) => {
                let spec = MenuSpec {
                    items: vec![MenuEntry::Separator],
                };
                cx.show_menu(self, spec, at);
                cx.set_clipboard(self, SECRET.into());
                Handled::Yes
            }
            (Mode::ClickCopy, MouseButton::Left) if local.contains(at) => {
                cx.set_clipboard(self, SECRET.into());
                Handled::Yes
            }
            _ => Handled::No,
        }
    }
}

impl Widget for ClipField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        self.bounds.size()
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::Key {
                key: Key::Char('c'),
                down: true,
                ..
            } => {
                if let Mode::CopyAndFocus(next) = self.mode {
                    cx.set_clipboard(self, SECRET.into());
                    cx.request_focus(self, next);
                    return Handled::Yes;
                }
                Handled::No
            }
            Event::MouseDown { button, at, .. } => self.handle_mouse(cx, button, at),
            _ => Handled::No,
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, self.role, "Field", b.bounds(self.bounds.size()));
        node.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(node))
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

fn has_clipboard(effects: &[AppEffect]) -> bool {
    effects
        .iter()
        .any(|fx| matches!(fx, AppEffect::Clipboard(_)))
}

fn cmd_c() -> Event {
    Event::Key {
        key: Key::Char('c'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    }
}

#[test]
fn secure_field_moving_focus_to_plain_field_cannot_queue_clipboard() {
    let (sec_id, plain_id) = (NodeId::next(), NodeId::next());
    let rect = Rect::new(0.0, 0.0, 120.0, 32.0);
    let sec = ClipField {
        id: sec_id,
        role: Role::SecureTextField,
        bounds: rect,
        mode: Mode::CopyAndFocus(Some(plain_id)),
    };
    let plain = ClipField {
        id: plain_id,
        role: Role::TextField,
        bounds: rect,
        mode: Mode::CopyAndFocus(None),
    };
    let mut app = App::new(
        Box::new(Column::new().push(sec).push(plain)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(sec_id)).0);

    let fx = app.handle(cmd_c());
    assert_eq!(app.focus(), Some(plain_id));
    assert!(!has_clipboard(&fx));
}

#[test]
fn plain_field_moving_focus_into_secure_field_drops_clipboard_for_that_event() {
    let (plain_id, sec_id) = (NodeId::next(), NodeId::next());
    let rect = Rect::new(0.0, 0.0, 120.0, 32.0);
    let plain = ClipField {
        id: plain_id,
        role: Role::TextField,
        bounds: rect,
        mode: Mode::CopyAndFocus(Some(sec_id)),
    };
    let sec = ClipField {
        id: sec_id,
        role: Role::SecureTextField,
        bounds: rect,
        mode: Mode::CopyAndFocus(None),
    };
    let mut app = App::new(
        Box::new(Column::new().push(plain).push(sec)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(plain_id)).0);

    let fx = app.handle(cmd_c());
    assert_eq!(app.focus(), Some(sec_id));
    assert!(!has_clipboard(&fx));
}

#[test]
fn unfocused_secure_widget_drops_clipboard_while_plain_field_keeps_focus() {
    let (plain_id, sec_id) = (NodeId::next(), NodeId::next());
    let rect = Rect::new(0.0, 0.0, 120.0, 32.0);
    let plain = ClipField {
        id: plain_id,
        role: Role::TextField,
        bounds: rect,
        mode: Mode::CopyAndFocus(Some(plain_id)),
    };
    let sec = ClipField {
        id: sec_id,
        role: Role::SecureTextField,
        bounds: rect,
        mode: Mode::ClickCopy,
    };
    let mut app = App::new(
        Box::new(Column::new().push(plain).push(sec)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(plain_id)).0);
    let click_sec = Event::MouseDown {
        at: Point::new(10.0, 40.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    };
    assert!(!has_clipboard(&app.handle(click_sec)));
}

#[test]
fn secure_field_show_menu_and_clipboard_combo_drops_clipboard_effect() {
    let sec_id = NodeId::next();
    let menu_sec = ClipField {
        id: sec_id,
        role: Role::SecureTextField,
        bounds: Rect::new(0.0, 0.0, 120.0, 32.0),
        mode: Mode::MenuAndCopy,
    };
    let mut app = App::new(Box::new(Column::new().push(menu_sec)), Theme::light());
    assert!(app.set_focus(Some(sec_id)).0);
    let right_click = Event::MouseDown {
        at: Point::new(10.0, 10.0),
        button: MouseButton::Right,
        mods: Mods::NONE,
        clicks: 1,
    };
    let fx = app.handle(right_click);
    assert!(!has_clipboard(&fx));
    assert!(fx.iter().any(|e| matches!(e, AppEffect::ShowMenu { .. })));
}

struct CachedSecure {
    id: NodeId,
    shown: std::rc::Rc<std::cell::RefCell<bool>>,
    queued: std::rc::Rc<std::cell::RefCell<Vec<AppEffect>>>,
}

impl Widget for CachedSecure {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !*self.shown.borrow() {
            return None;
        }
        let node = A11yNode::new(
            self.id,
            Role::SecureTextField,
            "Cached",
            b.bounds(Size::new(120.0, 32.0)),
        );
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

type SharedFlag = std::rc::Rc<std::cell::RefCell<bool>>;
type SharedFx = std::rc::Rc<std::cell::RefCell<Vec<AppEffect>>>;

fn cached_secure_rig() -> (App, NodeId, NodeId, SharedFlag, SharedFx) {
    let (plain_id, raw_sec) = (NodeId::next(), NodeId::next());
    let shown = std::rc::Rc::new(std::cell::RefCell::new(true));
    let queued = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let plain = ClipField {
        id: plain_id,
        role: Role::TextField,
        bounds: Rect::new(0.0, 0.0, 120.0, 32.0),
        mode: Mode::CopyAndFocus(None),
    };
    let sec = CachedSecure {
        id: raw_sec,
        shown: shown.clone(),
        queued: queued.clone(),
    };
    let mut app = App::new(
        Box::new(Column::new().push(plain).push(sec)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(plain_id)).0);
    (app, plain_id, raw_sec, shown, queued)
}

#[test]
fn cached_secure_field_returning_under_retired_alias_drops_queued_clipboard() {
    let (mut app, plain_id, raw_sec, shown, queued) = cached_secure_rig();
    *shown.borrow_mut() = false;
    let _ = app.update_root(|_, _| ());

    queued
        .borrow_mut()
        .push(AppEffect::Clipboard(SECRET.into()));
    *shown.borrow_mut() = true;
    let fx = app.update_root(|_, _| ());
    assert_eq!(app.focus(), Some(plain_id));
    assert!(app.a11y_snapshot().node(raw_sec).is_none());
    assert!(!has_clipboard(&fx));
}
