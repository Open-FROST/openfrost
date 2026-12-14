//! These tests verify context menu command routing and eligibility checks on the menu opener.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::effects::{
    is_secure_focus, route_context_menu_command, run_effect_batch, track_right_down, EffectBatch,
    EffectHost,
};
use ofw_mac::menu::{MacMenuItem, MenuAction};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Cursor, Event, EventCx,
    Handled, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx, Point, Role, Size,
    States, Theme, Widget,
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
    fn deliver_to_opener_mut(&mut self, id: NodeId, ev: &mut Event) {
        let before = self.app.a11y_snapshot();
        let (_, effects) = self.app.deliver_to_opener_mut(id, ev);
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
    spec: MenuSpec,
    commands: Rc<RefCell<Vec<u32>>>,
    right_ups: Rc<RefCell<usize>>,
}

impl MenuLeaf {
    fn menu(id: NodeId, states: Rc<RefCell<States>>, cmds: Rc<RefCell<Vec<u32>>>) -> MenuLeaf {
        let items = vec![MenuEntry::Item {
            id: 7,
            title: "Act".into(),
            key: None,
            enabled: true,
        }];
        MenuLeaf {
            id,
            states,
            spec: MenuSpec { items },
            commands: cmds,
            right_ups: Rc::new(RefCell::new(0)),
        }
    }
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
                at,
                button: MouseButton::Right,
                ..
            } => cx.show_menu(self, self.spec.clone(), at),
            Event::MouseUp {
                button: MouseButton::Right,
                ..
            } => *self.right_ups.borrow_mut() += 1,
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

fn spec_rig(items: Vec<MenuEntry>) -> (OpenerHost, Rc<RefCell<usize>>, Rc<RefCell<usize>>) {
    let right_ups = Rc::new(RefCell::new(0));
    let popups = Rc::new(RefCell::new(0));
    let popups_seen = popups.clone();
    let leaf = MenuLeaf {
        id: NodeId::next(),
        states: Rc::new(RefCell::new(States::FOCUSABLE)),
        spec: MenuSpec { items },
        commands: Rc::new(RefCell::new(Vec::new())),
        right_ups: right_ups.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(leaf)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let host = OpenerHost::new(
        app,
        Box::new(move |_, _| {
            *popups_seen.borrow_mut() += 1;
            true
        }),
    );
    (host, popups, right_ups)
}

#[test]
fn empty_or_separator_only_menu_skips_popup_and_leaves_right_press_stored() {
    assert!(!ofw_mac::menu::has_popup_items(&[]));
    assert!(!ofw_mac::menu::has_popup_items(&[MacMenuItem::Separator]));
    for items in [Vec::new(), vec![MenuEntry::Separator, MenuEntry::Separator]] {
        let (mut host, popups, right_ups) = spec_rig(items);
        host.send(right_press(10.0, 10.0));
        assert_eq!(*popups.borrow(), 0);
        assert_eq!(*right_ups.borrow(), 0);
        assert_eq!(host.right_down, Some(Point::new(10.0, 10.0)));
    }
}
