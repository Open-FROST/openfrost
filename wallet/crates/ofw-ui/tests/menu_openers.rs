//! These tests verify that a context menu's command reaches the widget that opened the menu, and
//! no other. A widget whose id differs from its node's id still gets its commands, and a widget
//! whose id names another widget's node never hands its commands to that widget.

mod publisher_support;

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx, Point, Role,
    Size, States, Theme, Widget,
};
use publisher_support::{node, PART_SIZE};

type Heard = Rc<RefCell<Vec<Event>>>;

/// `Opener` publishes a focusable button under `node` when it has one, and declares it as its
/// focus stop. A press or the menu key opens a context menu. It records every event it gets.
struct Opener {
    id: NodeId,
    node: Option<NodeId>,
    heard: Heard,
}

impl Widget for Opener {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        let menu_key = matches!(
            ev,
            Event::Key {
                key: Key::Menu,
                down: true,
                ..
            }
        );
        if menu_key || matches!(ev, Event::MouseDown { .. }) {
            let items = vec![MenuEntry::Separator];
            cx.show_menu(MenuSpec { items }, Point::ZERO);
        }
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.node.into_iter().collect()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut button = node(self.node?, Role::Button, b);
        button.states = States::FOCUSABLE;
        Some(b.add_leaf(button))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn opener(id: NodeId, node: Option<NodeId>) -> (Opener, Heard) {
    let heard = Heard::default();
    let opener = Opener {
        id,
        node,
        heard: heard.clone(),
    };
    (opener, heard)
}

/// `opener_of` gives the opener the first `ShowMenu` in `effects` names.
fn opener_of(effects: &[AppEffect]) -> NodeId {
    let opener = effects.iter().find_map(|effect| match effect {
        AppEffect::ShowMenu { opener, .. } => *opener,
        _ => None,
    });
    opener.expect("the widget opened a menu")
}

/// `commands` counts the menu commands in `heard`.
fn commands(heard: &Heard) -> usize {
    let heard = heard.borrow();
    heard
        .iter()
        .filter(|ev| matches!(ev, Event::MenuCommand(_)))
        .count()
}

#[test]
fn a_widget_whose_id_differs_from_its_node_gets_its_commands() {
    let node = NodeId::next();
    let (widget, heard) = opener(NodeId::next(), Some(node));
    let mut app = App::new(Box::new(Column::new().push(widget)), Theme::light());
    assert!(app.set_focus(Some(node)).0);
    let menu = Event::Key {
        key: Key::Menu,
        mods: Mods::NONE,
        down: true,
    };
    let opener = opener_of(&app.handle(menu));
    let (handled, _) = app.deliver_to_opener(opener, Event::MenuCommand(1));
    assert!(
        handled.is_handled() && commands(&heard) == 1,
        "the opener lost its command"
    );
}

#[test]
fn a_widget_whose_id_names_another_widgets_node_keeps_its_commands() {
    let node = NodeId::next();
    let (impostor, impostor_heard) = opener(node, None);
    let (publisher, publisher_heard) = opener(NodeId::next(), Some(node));
    let root = Column::new().push(impostor).push(publisher);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let press = Event::MouseDown {
        at: Point::new(4.0, 4.0),
        button: MouseButton::Right,
        mods: Mods::NONE,
        clicks: 1,
    };
    let opener = opener_of(&app.handle(press));
    let _ = app.deliver_to_opener(opener, Event::MenuCommand(1));
    assert_eq!(
        commands(&publisher_heard),
        0,
        "another widget took the command"
    );
    assert_eq!(commands(&impostor_heard), 1, "the opener lost its command");
}
