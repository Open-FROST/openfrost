//! These tests verify context menu routing, right-button release and secure clipboard blocking.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::effects::{
    is_secure_focus, route_context_menu_command, run_effects, track_right_down, EffectHost,
};
use ofw_mac::menu::{
    menu_action_event, menu_command_event, translate_menu_spec, MacMenuItem, MenuAction, CMD_COPY,
    CMD_PASTE, CMD_SETTINGS,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Cursor,
    Event, EventCx, Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId,
    PaintCx, Point, Role, Size, States, Theme, Widget,
};

struct FakeHost {
    app: App,
    right_down: Option<Point>,
    opener: Option<NodeId>,
    clipboard: Option<String>,
    pick_index: Option<usize>,
    last_menu: Vec<MacMenuItem>,
}

impl FakeHost {
    fn new(app: App, pick_index: Option<usize>) -> FakeHost {
        FakeHost {
            app,
            right_down: None,
            opener: None,
            clipboard: None,
            pick_index,
            last_menu: Vec::new(),
        }
    }

    fn send(&mut self, ev: Event) {
        track_right_down(&mut self.right_down, &ev);
        let effects = self.app.handle(ev);
        run_effects(self, effects);
    }
}

impl EffectHost for FakeHost {
    fn is_secure_focus(&self) -> bool {
        is_secure_focus(&self.app.a11y_snapshot())
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn write_clipboard(&mut self, text: &str) {
        self.clipboard = Some(text.to_string());
    }
    fn popup_context_menu(&mut self, items: &[MacMenuItem], _at: Point) -> bool {
        self.last_menu = items.to_vec();
        if let Some(idx) = self.pick_index.take() {
            if let Some(MacMenuItem::Action { action, .. }) = items.get(idx) {
                match *action {
                    MenuAction::Context(id) => route_context_menu_command(self, id),
                    other => {
                        if let Some(ev) = menu_action_event(other, None) {
                            self.send(ev);
                        }
                    }
                }
            }
        }
        true
    }
    fn replace_menu_opener(&mut self, opener: Option<NodeId>) -> Option<NodeId> {
        std::mem::replace(&mut self.opener, opener)
    }
    fn menu_opener(&self) -> Option<NodeId> {
        self.opener
    }
    fn deliver_to_opener_mut(&mut self, id: NodeId, ev: &mut Event) {
        let (_, effects) = self.app.deliver_to_opener_mut(id, ev);
        run_effects(self, effects);
    }
    fn take_right_down_point(&mut self) -> Option<Point> {
        self.right_down.take()
    }
    fn dispatch_event(&mut self, ev: Event) {
        self.send(ev);
    }
    fn request_redraw(&mut self) {}
}

struct MenuAndDragProbe {
    id: NodeId,
    role: Role,
    pressed_left: bool,
    commands: Rc<RefCell<Vec<u32>>>,
    drag_points: Rc<RefCell<Vec<Point>>>,
}

fn show_probe_menu(caller: &dyn Widget, cx: &mut EventCx, at: Point) {
    let spec = MenuSpec {
        items: vec![MenuEntry::Item {
            id: 6,
            title: "Six".into(),
            key: None,
            enabled: true,
        }],
    };
    cx.show_menu(caller, spec, at);
}

impl Widget for MenuAndDragProbe {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 40.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::MouseDown {
                at,
                button: MouseButton::Right,
                ..
            } => show_probe_menu(self, cx, at),
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => self.pressed_left = true,
            Event::MouseMove { at, .. } => {
                self.drag_points.borrow_mut().push(at);
                if std::mem::take(&mut self.pressed_left) {
                    cx.capture_pointer(self, self.id);
                }
            }
            Event::MenuCommand(id) => self.commands.borrow_mut().push(id),
            _ => return Handled::No,
        }
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Probe",
            b.bounds(Size::new(100.0, 40.0)),
        );
        node.states = States::FOCUSABLE;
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

struct ProbeRig {
    app: App,
    commands: Rc<RefCell<Vec<u32>>>,
    drag_points: Rc<RefCell<Vec<Point>>>,
}

fn make_probe_app(role: Role) -> ProbeRig {
    let id = NodeId::next();
    let commands = Rc::new(RefCell::new(Vec::new()));
    let drag_points = Rc::new(RefCell::new(Vec::new()));
    let probe = MenuAndDragProbe {
        id,
        role,
        pressed_left: false,
        commands: commands.clone(),
        drag_points: drag_points.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(probe)), Theme::light());
    app.resize(Size::new(240.0, 140.0), 1.0);
    assert!(app.set_focus(Some(id)).0);
    ProbeRig {
        app,
        commands,
        drag_points,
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

#[test]
fn context_menu_spec_with_id_6_gives_menu_command_6_and_no_quit() {
    let spec = MenuSpec {
        items: vec![MenuEntry::Item {
            id: 6,
            title: "Freeze".into(),
            key: None,
            enabled: true,
        }],
    };
    let items = translate_menu_spec(&spec);
    assert!(matches!(
        &items[0],
        MacMenuItem::Action {
            action: MenuAction::Context(6),
            ..
        }
    ));
    assert_eq!(
        menu_action_event(MenuAction::Context(6), None),
        Some(Event::MenuCommand(6))
    );

    let rig = make_probe_app(Role::Button);
    let mut host = FakeHost::new(rig.app, Some(0));
    host.send(press(Point::new(20.0, 15.0), MouseButton::Right));
    assert_eq!(*rig.commands.borrow(), vec![6]);
}

#[test]
fn right_button_is_no_longer_held_after_context_menu() {
    let rig = make_probe_app(Role::Button);
    let mut host = FakeHost::new(rig.app, None);
    let (inside, outside) = (Point::new(20.0, 15.0), Point::new(180.0, 110.0));
    host.send(press(inside, MouseButton::Right));
    host.send(press(inside, MouseButton::Left));
    host.send(Event::MouseMove {
        at: inside,
        mods: Mods::NONE,
    });
    host.send(Event::MouseUp {
        at: outside,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    host.send(Event::MouseMove {
        at: outside,
        mods: Mods::NONE,
    });
    assert_eq!(*rig.drag_points.borrow(), vec![inside]);
}

#[test]
fn clipboard_effect_is_dropped_while_secure_field_holds_focus() {
    let plain = make_probe_app(Role::TextField);
    let mut plain_host = FakeHost::new(plain.app, None);
    run_effects(&mut plain_host, vec![AppEffect::Clipboard("ok".into())]);
    assert_eq!(plain_host.clipboard.as_deref(), Some("ok"));

    let sec = make_probe_app(Role::SecureTextField);
    let mut sec_host = FakeHost::new(sec.app, None);
    run_effects(&mut sec_host, vec![AppEffect::Clipboard("hunter2".into())]);
    assert_eq!(sec_host.clipboard, None);
}

#[test]
fn menu_bar_commands_emit_shortcuts_and_paste_events() {
    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    let key_c = Event::Key {
        key: Key::Char('c'),
        mods: cmd,
        down: true,
    };
    let key_comma = Event::Key {
        key: Key::Char(','),
        mods: cmd,
        down: true,
    };
    assert_eq!(menu_command_event(CMD_COPY, None), Some(key_c));
    assert_eq!(menu_command_event(CMD_SETTINGS, None), Some(key_comma));
    assert_eq!(
        menu_command_event(CMD_PASTE, Some("bc1qtest".into())),
        Some(Event::Paste("bc1qtest".into()))
    );
    assert_eq!(menu_command_event(CMD_PASTE, None), None);
    assert_eq!(menu_command_event(CMD_PASTE, Some(String::new())), None);
}
