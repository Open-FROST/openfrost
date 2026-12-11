//! These tests verify that a context menu's command reaches the widget that opened the menu, and
//! no other. A widget whose id differs from its node's id still gets its commands, and a widget
//! whose id names another widget's node never hands its commands to that widget. A menu a widget
//! queues names that widget, whatever opener it supplies. An opener that takes no keys refuses.

mod common;
mod publisher_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::ModalCard;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, PaintCx, Point, Role,
    Size, States, Theme, Widget,
};
use publisher_support::{node, plain, queue_secret, PART_SIZE};

type Heard = Rc<RefCell<Vec<Event>>>;

/// `Opener` publishes a focusable button under `node` when it has one, and declares it as its
/// focus stop. The button is disabled while `disabled` holds. A press or the menu key opens a
/// context menu. It records every event it gets.
struct Opener {
    id: NodeId,
    node: Option<NodeId>,
    disabled: Rc<Cell<bool>>,
    heard: Heard,
}

/// `Queuer` publishes a button under `node` that offers a context menu. On `ShowMenu` it queues a
/// menu that names `node` as the opener, which is a bug: the opener names a widget. It records
/// every event it gets.
struct Queuer {
    id: NodeId,
    node: NodeId,
    queued: Rc<RefCell<Vec<AppEffect>>>,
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
            cx.show_menu(self, MenuSpec { items }, Point::ZERO);
        }
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.node.into_iter().collect()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut button = node(self.node?, Role::Button, b);
        button.states = States::FOCUSABLE;
        if self.disabled.get() {
            button.states |= States::DISABLED;
        }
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

impl Widget for Queuer {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut button = node(self.node, Role::Button, b);
        button.actions.show_menu = true;
        Some(b.add_leaf(button))
    }
    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if action != A11yAction::ShowMenu {
            return A11yResult::Unsupported;
        }
        self.queued.borrow_mut().push(AppEffect::ShowMenu {
            opener: Some(id),
            spec: MenuSpec {
                items: vec![MenuEntry::Separator],
            },
            at: Point::ZERO,
        });
        A11yResult::Handled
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

fn opener(id: NodeId, node: Option<NodeId>) -> (Opener, Heard) {
    let heard = Heard::default();
    let opener = Opener {
        id,
        node,
        disabled: Rc::new(Cell::new(false)),
        heard: heard.clone(),
    };
    (opener, heard)
}

fn menu_key() -> Event {
    Event::Key {
        key: Key::Menu,
        mods: Mods::NONE,
        down: true,
    }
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
    let opener = opener_of(&app.handle(menu_key()));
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

#[test]
fn a_menu_a_widget_queues_names_that_widget_whatever_opener_it_supplies() {
    let node = NodeId::next();
    let (bystander, bystander_heard) = opener(node, Some(NodeId::next()));
    let queuer = Queuer {
        id: NodeId::next(),
        node,
        queued: Rc::default(),
        heard: Heard::default(),
    };
    let heard = queuer.heard.clone();
    let root = Column::new().push(bystander).push(queuer);
    let mut app = App::new(Box::new(root), Theme::light());
    let (_, effects) = app.perform_a11y(node, A11yAction::ShowMenu, None);
    let _ = app.deliver_to_opener(opener_of(&effects), Event::MenuCommand(1));
    assert_eq!(
        commands(&bystander_heard),
        0,
        "a bystander took the command"
    );
    assert_eq!(commands(&heard), 1, "the opener lost its command");
}

/// `Change` names what happens to an opener after it opened its menu.
enum Change {
    Disable,
    Cover,
}

/// `refused_after` opens a menu from an opener, then disables the opener or covers it with a
/// modal, as `change` says. It queues a write on a plain sibling, and gives what delivering a
/// command to the opener returns.
fn refused_after(change: Change) -> (Handled, Vec<AppEffect>) {
    let node = NodeId::next();
    let (widget, _) = opener(NodeId::next(), Some(node));
    let disabled = widget.disabled.clone();
    let sibling = plain(false);
    let queued = sibling.queued.clone();
    let open = Rc::new(RefCell::new(false));
    let card = ModalCard::new(NodeId::next(), open.clone(), Rc::default());
    let root = Column::new().push(widget).push(sibling).push(card);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(node)).0);
    let opener = opener_of(&app.handle(menu_key()));
    match change {
        Change::Disable => disabled.set(true),
        Change::Cover => *open.borrow_mut() = true,
    }
    let _ = app.update_root(|_, _| ());
    queue_secret(&queued);
    app.deliver_to_opener(opener, Event::MenuCommand(1))
}

#[test]
fn a_disabled_opener_refuses_its_command_with_no_effects() {
    let (handled, effects) = refused_after(Change::Disable);
    assert!(
        !handled.is_handled(),
        "the disabled opener took the command"
    );
    assert!(effects.is_empty(), "the refusal ran the event: {effects:?}");
}

#[test]
fn an_opener_behind_a_modal_refuses_its_command_with_no_effects() {
    let (handled, effects) = refused_after(Change::Cover);
    assert!(!handled.is_handled(), "the covered opener took the command");
    assert!(effects.is_empty(), "the refusal ran the event: {effects:?}");
}
