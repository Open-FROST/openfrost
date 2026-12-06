//! These tests verify context menu opener routing and right-button cleanup when no popup runs.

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

type PopupHook = Box<dyn FnMut(&mut OpenerHost, &[MacMenuItem]) -> bool>;

struct OpenerHost {
    app: App,
    right_down: Option<Point>,
    opener: Option<NodeId>,
    on_popup: Option<PopupHook>,
}

impl OpenerHost {
    fn new(app: App, on_popup: PopupHook) -> OpenerHost {
        OpenerHost {
            app,
            right_down: None,
            opener: None,
            on_popup: Some(on_popup),
        }
    }

    fn send(&mut self, ev: Event) {
        track_right_down(&mut self.right_down, &ev);
        let before = self.app.a11y_snapshot();
        let (_, effects) = self.app.handle_event(ev);
        let after = self.app.a11y_snapshot();
        run_effect_batch(self, EffectBatch::from_snapshots(&before, &after, effects));
    }
}

impl EffectHost for OpenerHost {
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
    fn deliver_to_opener(&mut self, id: NodeId, ev: Event) {
        let before = self.app.a11y_snapshot();
        let (_, effects) = self.app.deliver_to(id, ev);
        let after = self.app.a11y_snapshot();
        run_effect_batch(self, EffectBatch::from_snapshots(&before, &after, effects));
    }
    fn popup_context_menu(&mut self, items: &[MacMenuItem], _at: Point) -> bool {
        let Some(mut hook) = self.on_popup.take() else {
            return true;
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

struct MenuLeaf {
    id: NodeId,
    states: Rc<RefCell<States>>,
    captures_right: bool,
    commands: Rc<RefCell<Vec<u32>>>,
    moves: Rc<RefCell<Vec<Point>>>,
}

impl MenuLeaf {
    fn menu(id: NodeId, states: Rc<RefCell<States>>, cmds: Rc<RefCell<Vec<u32>>>) -> MenuLeaf {
        MenuLeaf {
            id,
            states,
            captures_right: false,
            commands: cmds,
            moves: Rc::new(RefCell::new(Vec::new())),
        }
    }
}

fn open_item_menu(cx: &mut EventCx, at: Point) {
    let items = vec![MenuEntry::Item {
        id: 7,
        title: "Act".into(),
        key: None,
        enabled: true,
    }];
    cx.show_menu(MenuSpec { items }, at);
}

impl Widget for MenuLeaf {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 30.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::MouseDown {
                button: MouseButton::Right,
                ..
            } if self.captures_right => cx.capture_pointer(self.id),
            Event::MouseDown {
                at,
                button: MouseButton::Right,
                ..
            } => open_item_menu(cx, at),
            Event::Key {
                key: Key::Menu,
                down: true,
                ..
            } => open_item_menu(cx, Point::ZERO),
            Event::MouseMove { at, .. } if self.captures_right => self.moves.borrow_mut().push(at),
            Event::MenuCommand(cmd) => self.commands.borrow_mut().push(cmd),
            _ => return Handled::No,
        }
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, "L", b.bounds(Size::new(100.0, 30.0)));
        node.states = *self.states.borrow();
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

type TwoLeafRig = (App, NodeId, Rc<RefCell<States>>, [Rc<RefCell<Vec<u32>>>; 2]);

fn two_leaf_rig() -> TwoLeafRig {
    let (a_id, b_id) = (NodeId::next(), NodeId::next());
    let a_states = Rc::new(RefCell::new(States::FOCUSABLE));
    let logs = std::array::from_fn(|_| Rc::new(RefCell::new(Vec::new())));
    let a = MenuLeaf::menu(a_id, a_states.clone(), logs[0].clone());
    let b = MenuLeaf::menu(
        b_id,
        Rc::new(RefCell::new(States::FOCUSABLE)),
        logs[1].clone(),
    );
    let mut app = App::new(Box::new(Column::new().push(a).push(b)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert!(app.set_focus(Some(a_id)).0);
    (app, b_id, a_states, logs)
}

fn pick_first_context(host: &mut OpenerHost, items: &[MacMenuItem]) {
    if let Some(MacMenuItem::Action {
        action: MenuAction::Context(id),
        ..
    }) = items.first()
    {
        route_context_menu_command(host, *id);
    }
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
fn show_menu_delivers_command_to_opener_even_after_focus_moves() {
    let (app, b_id, _, logs) = two_leaf_rig();
    let mut host = OpenerHost::new(
        app,
        Box::new(move |h, items| {
            assert!(h.app.set_focus(Some(b_id)).0);
            pick_first_context(h, items);
            true
        }),
    );
    host.send(right_press(10.0, 10.0));
    assert_eq!(*logs[0].borrow(), vec![7]);
    assert!(logs[1].borrow().is_empty());
}

#[test]
fn context_menu_command_drops_when_opener_turns_ineligible_or_leaves_tree() {
    for blocked in [
        Some(States::FOCUSABLE | States::DISABLED),
        Some(States::FOCUSABLE | States::INACCESSIBLE),
        None,
    ] {
        let (app, _, a_states, logs) = two_leaf_rig();
        let mut host = OpenerHost::new(
            app,
            Box::new(move |h, items| {
                match blocked {
                    Some(s) => {
                        *a_states.borrow_mut() = s;
                        h.app.republish();
                    }
                    None => drop(h.app.set_root(Box::new(Column::new()))),
                }
                pick_first_context(h, items);
                true
            }),
        );
        host.send(right_press(10.0, 10.0));
        assert!(logs.iter().all(|log| log.borrow().is_empty()));
    }
}

fn drag_and_menu_app() -> (App, Rc<RefCell<Vec<Point>>>) {
    let (drag_id, menu_id) = (NodeId::next(), NodeId::next());
    let moves = Rc::new(RefCell::new(Vec::new()));
    let drag = MenuLeaf {
        id: drag_id,
        states: Rc::new(RefCell::new(States::FOCUSABLE)),
        captures_right: true,
        commands: Rc::new(RefCell::new(Vec::new())),
        moves: moves.clone(),
    };
    let menu = MenuLeaf::menu(
        menu_id,
        Rc::new(RefCell::new(States::FOCUSABLE)),
        Rc::new(RefCell::new(Vec::new())),
    );
    let mut app = App::new(
        Box::new(Column::new().push(drag).push(menu)),
        Theme::light(),
    );
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert!(app.set_focus(Some(menu_id)).0);
    (app, moves)
}

#[test]
fn unpopped_or_failed_right_press_clears_so_later_menu_keeps_held_right_drag() {
    let (app, moves) = drag_and_menu_app();
    let mut host = OpenerHost::new(app, Box::new(|_, _| false));
    host.send(right_press(10.0, 45.0));
    assert_eq!(host.right_down, None);

    host.on_popup = Some(Box::new(|_, _| true));
    host.send(right_press(10.0, 10.0));
    assert_eq!(host.right_down, None);
    host.send(Event::Key {
        key: Key::Menu,
        mods: Mods::NONE,
        down: true,
    });
    host.send(Event::MouseMove {
        at: Point::new(180.0, 110.0),
        mods: Mods::NONE,
    });
    assert_eq!(*moves.borrow(), vec![Point::new(180.0, 110.0)]);
}
