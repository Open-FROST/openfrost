//! These tests verify that a right-button press lives until its release, window blur, window
//! close or popup synthetic release.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::effects::{
    is_secure_focus, route_context_menu_command, run_effect_batch, track_right_down, EffectBatch,
    EffectHost,
};
use ofw_mac::menu::{MacMenuItem, MenuAction};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Cursor, Event, EventCx,
    Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx, Point, Role,
    Size, States, Theme, Widget,
};

type PopupHook = Box<dyn FnMut(&mut PressHost, &[MacMenuItem]) -> bool>;

struct PressHost {
    app: App,
    right_down: Option<Point>,
    opener: Option<NodeId>,
    window_open: bool,
    on_popup: Option<PopupHook>,
}

impl PressHost {
    fn new(app: App, on_popup: PopupHook) -> PressHost {
        PressHost {
            app,
            right_down: None,
            opener: None,
            window_open: true,
            on_popup: Some(on_popup),
        }
    }

    fn send(&mut self, ev: Event) {
        if !self.window_open {
            return;
        }
        track_right_down(&mut self.right_down, &ev);
        let before = self.app.a11y_snapshot();
        let (_, effects) = self.app.handle_event(ev);
        let after = self.app.a11y_snapshot();
        run_effect_batch(self, EffectBatch::from_snapshots(&before, &after, effects));
    }

    fn close_window(&mut self) {
        self.window_open = false;
        self.right_down = None;
    }
}

impl EffectHost for PressHost {
    fn is_secure_focus(&self) -> bool {
        is_secure_focus(&self.app.a11y_snapshot())
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn write_clipboard(&mut self, _text: &str) {}
    fn replace_menu_opener(&mut self, opener: Option<NodeId>) -> Option<NodeId> {
        std::mem::replace(&mut self.opener, opener)
    }
    fn menu_opener(&self) -> Option<NodeId> {
        self.opener
    }
    fn deliver_to_opener_mut(&mut self, id: NodeId, ev: &mut Event) {
        if !self.window_open {
            return;
        }
        let before = self.app.a11y_snapshot();
        let (_, effects) = self.app.deliver_to_opener_mut(id, ev);
        let after = self.app.a11y_snapshot();
        run_effect_batch(self, EffectBatch::from_snapshots(&before, &after, effects));
    }
    fn popup_context_menu(&mut self, items: &[MacMenuItem], _at: Point) -> bool {
        let Some(mut hook) = self.on_popup.take().filter(|_| self.window_open) else {
            return self.window_open;
        };
        let ran = hook(self, items);
        self.on_popup = Some(hook);
        ran
    }
    fn take_right_down_point(&mut self) -> Option<Point> {
        self.right_down.take()
    }
    fn dispatch_event(&mut self, ev: Event) {
        self.send(ev);
    }
    fn request_redraw(&mut self) {}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightMode {
    MenuOnPress,
    CaptureThenMenuOnMove,
    PlainPress,
}

#[derive(Clone)]
struct PressLog {
    id: NodeId,
    commands: Rc<RefCell<Vec<u32>>>,
    moves: Rc<RefCell<Vec<Point>>>,
    right_ups: Rc<RefCell<Vec<Point>>>,
}

struct PressTarget {
    log: PressLog,
    mode: RightMode,
    menu_pending: bool,
}

fn open_item_menu(caller: &dyn Widget, cx: &mut EventCx, at: Point) {
    let items = vec![MenuEntry::Item {
        id: 7,
        title: "Act".into(),
        key: None,
        enabled: true,
    }];
    cx.show_menu(caller, MenuSpec { items }, at);
}

impl PressTarget {
    fn on_right_down(&mut self, cx: &mut EventCx, at: Point) {
        match self.mode {
            RightMode::MenuOnPress => open_item_menu(self, cx, at),
            RightMode::CaptureThenMenuOnMove => {
                self.menu_pending = true;
                cx.capture_pointer(self, self.log.id);
            }
            RightMode::PlainPress => {}
        }
    }
}

impl Widget for PressTarget {
    fn id(&self) -> NodeId {
        self.log.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 30.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::MouseDown {
                at,
                button: MouseButton::Right,
                ..
            } => self.on_right_down(cx, at),
            Event::MouseMove { at, .. } => {
                self.log.moves.borrow_mut().push(at);
                if std::mem::take(&mut self.menu_pending) {
                    open_item_menu(self, cx, at);
                }
            }
            Event::MouseUp {
                at,
                button: MouseButton::Right,
                ..
            } => self.log.right_ups.borrow_mut().push(at),
            Event::Key {
                key: Key::Menu,
                down: true,
                ..
            } => open_item_menu(self, cx, Point::ZERO),
            Event::MenuCommand(cmd) => self.log.commands.borrow_mut().push(cmd),
            _ => return Handled::No,
        }
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.log.id,
            Role::Button,
            "T",
            b.bounds(Size::new(100.0, 30.0)),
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

fn rig_for(mode: RightMode) -> (App, PressLog) {
    let log = PressLog {
        id: NodeId::next(),
        commands: Rc::new(RefCell::new(Vec::new())),
        moves: Rc::new(RefCell::new(Vec::new())),
        right_ups: Rc::new(RefCell::new(Vec::new())),
    };
    let target = PressTarget {
        log: log.clone(),
        mode,
        menu_pending: false,
    };
    let mut app = App::new(Box::new(Column::new().push(target)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert!(app.set_focus(Some(log.id)).0);
    (app, log)
}

fn right_press(x: f32, y: f32) -> Event {
    Event::MouseDown {
        at: Point::new(x, y),
        button: MouseButton::Right,
        mods: Mods::NONE,
        clicks: 1,
    }
}

#[test]
fn deferred_menu_on_captured_move_releases_right_press_and_ends_capture() {
    let (app, log) = rig_for(RightMode::CaptureThenMenuOnMove);
    let mut host = PressHost::new(
        app,
        Box::new(|h, items| {
            if let Some(MacMenuItem::Action {
                action: MenuAction::Context(id),
                ..
            }) = items.first()
            {
                route_context_menu_command(h, *id);
            }
            true
        }),
    );
    host.send(right_press(10.0, 10.0));
    host.send(Event::MouseMove {
        at: Point::new(20.0, 15.0),
        mods: Mods::NONE,
    });
    assert_eq!(*log.commands.borrow(), vec![7]);
    assert_eq!(*log.right_ups.borrow(), vec![Point::new(10.0, 10.0)]);
    host.send(Event::MouseMove {
        at: Point::new(180.0, 110.0),
        mods: Mods::NONE,
    });
    assert_eq!(*log.moves.borrow(), vec![Point::new(20.0, 15.0)]);
}

#[test]
fn blur_or_close_during_menu_loop_sends_no_synthetic_mouse_up() {
    for close in [false, true] {
        let (app, log) = rig_for(RightMode::MenuOnPress);
        let mut host = PressHost::new(
            app,
            Box::new(move |h, _| {
                if close {
                    h.close_window();
                } else {
                    h.send(Event::FocusWindow(false));
                }
                true
            }),
        );
        host.send(right_press(10.0, 10.0));
        assert!(log.right_ups.borrow().is_empty() && host.right_down.is_none());
    }
}

#[test]
fn menu_from_key_after_finished_right_click_sends_no_synthetic_mouse_up() {
    for mode in [RightMode::PlainPress, RightMode::MenuOnPress] {
        let (app, log) = rig_for(mode);
        let mut host = PressHost::new(app, Box::new(|_, _| true));
        host.send(right_press(10.0, 10.0));
        if mode == RightMode::PlainPress {
            host.send(Event::MouseUp {
                at: Point::new(10.0, 10.0),
                button: MouseButton::Right,
                mods: Mods::NONE,
            });
        }
        assert_eq!(log.right_ups.borrow().len(), 1);
        host.send(Event::Key {
            key: Key::Menu,
            mods: Mods::NONE,
            down: true,
        });
        assert_eq!(log.right_ups.borrow().len(), 1);
    }
}
