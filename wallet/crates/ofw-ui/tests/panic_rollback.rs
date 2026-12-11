//! These tests verify that a caught `A11yBuilder::build_child` panic rolls back partial subtree
//! nodes and widget records, and that an event-time context menu resolves aliased widget ids.

mod publisher_support;
mod secret_support;

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, AppEffect, Event,
    EventCx, Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, NodeIdMap,
    PaintCx, Point, Rect, Role, Size, States, TextInfo, Theme, Widget,
};
use publisher_support::{node, PART_SIZE, SECRET};
use secret_support::{events_hold_secret, holds_secret};

macro_rules! leaf_stub {
    () => {
        fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _: &mut PaintCx) {}
        fn children(&self) -> Vec<&dyn Widget> {
            Vec::new()
        }
        fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
            Vec::new()
        }
    };
}

struct Catcher<W>(NodeId, W);

impl<W: Widget> Widget for Catcher<W> {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.1.layout(cx, max)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(
            Rect::from_origin_size(Point::ZERO, PART_SIZE),
            &mut self.1,
            ev,
        )
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _ = b.build_child(&self.1);
        }));
        None
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.1.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.1]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.1]
    }
}

struct SecretLeaf {
    id: NodeId,
    text: Rc<Cell<&'static str>>,
    boom: Rc<Cell<bool>>,
    hits: Rc<Cell<(usize, usize)>>,
    menu: bool,
}

impl Widget for SecretLeaf {
    leaf_stub!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, _: &Event) -> Handled {
        let (c, a) = self.hits.get();
        self.hits.set((c + 1, a));
        if self.menu {
            let items = vec![MenuEntry::Separator];
            cx.show_menu(self, MenuSpec { items }, Point::ZERO);
        }
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut n = node(self.id, Role::TextField, b);
        n.states = States::FOCUSABLE | States::EDITABLE;
        n.actions.press = true;
        n.text = Some(TextInfo {
            value: self.text.get().into(),
            ..TextInfo::default()
        });
        let id = b.add_leaf(n);
        assert!(!self.boom.get(), "build panic");
        Some(id)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        let (c, a) = self.hits.get();
        self.hits.set((c, a + 1));
        A11yResult::Handled
    }
}

struct Pair(NodeId, SecretLeaf, SecretLeaf, bool);

impl Widget for Pair {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(
            Rect::from_origin_size(Point::ZERO, PART_SIZE),
            &mut self.1,
            ev,
        )
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let first_id = b.build_child(&self.1);
        let _ = b.build_child(&self.2);
        let role = if self.3 {
            Role::Dialog
        } else {
            Role::SecureTextField
        };
        let mut own = node(self.0, role, b);
        if self.3 {
            own.states = States::MODAL;
        } else {
            own.relations.owns.extend(first_id);
        }
        Some(b.add_leaf(own))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.1.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.1, &self.2]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.1, &mut self.2]
    }
}

struct KeyedMenu(A11yKey, NodeId, Rc<Cell<bool>>, Rc<Cell<usize>>);

impl Widget for KeyedMenu {
    leaf_stub!();
    fn id(&self) -> NodeId {
        self.1
    }
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::MouseDown { .. } => {
                let items = vec![MenuEntry::Separator];
                cx.show_menu(self, MenuSpec { items }, Point::ZERO);
                self.1 = cx.id_for_key(self.0.clone());
                Handled::Yes
            }
            Event::MenuCommand(_) => {
                self.3.set(self.3.get() + 1);
                Handled::Yes
            }
            _ => Handled::No,
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.2.get().then(|| {
            let mut btn = A11yNode::new(self.1, Role::Button, "Menu", b.bounds(PART_SIZE));
            btn.states = States::FOCUSABLE;
            b.add_leaf(btn)
        })
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
}

fn leaf(id: NodeId, text: Rc<Cell<&'static str>>, boom: Rc<Cell<bool>>, menu: bool) -> SecretLeaf {
    SecretLeaf {
        id,
        text,
        boom,
        hits: Rc::new(Cell::new((0, 0))),
        menu,
    }
}

fn click() -> Event {
    Event::MouseDown {
        at: Point::new(5.0, 5.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

#[test]
fn caught_build_panic_rolls_back_unsealed_echo_and_scrubs_secret_events() {
    let (text, boom) = (Rc::new(Cell::new("plain")), Rc::new(Cell::new(false)));
    let echo = leaf(NodeId::next(), text.clone(), Rc::default(), false);
    let helper = leaf(NodeId::next(), Rc::new(Cell::new("")), boom.clone(), false);
    let pair = Pair(NodeId::next(), echo, helper, false);
    let mut app = App::new(Box::new(Catcher(NodeId::next(), pair)), Theme::light());
    text.set(SECRET);
    boom.set(true);
    let _ = app.update_root(|_, _| ());
    assert!(!app.is_locked() && !holds_secret(&app.a11y_snapshot(), SECRET));
    assert!(!events_hold_secret(&app.take_a11y_events(), SECRET));
}

#[test]
fn caught_build_panic_before_secure_upgrade_drops_half_built_node() {
    let (text, boom) = (Rc::new(Cell::new("plain")), Rc::new(Cell::new(false)));
    let field_id = NodeId::next();
    let field = leaf(field_id, text.clone(), boom.clone(), false);
    let hits = field.hits.clone();
    let mut app = App::new(Box::new(Catcher(NodeId::next(), field)), Theme::light());
    text.set(SECRET);
    let _ = app.update_root(|_, _| ());
    boom.set(true);
    let _ = app.update_root(|_, _| ());
    let snap = app.a11y_snapshot();
    assert!(snap.node(field_id).is_none() && !holds_secret(&snap, SECRET));
    assert!(!events_hold_secret(&app.take_a11y_events(), SECRET));
    let _ = app.handle(Event::Key {
        key: Key::Char('a'),
        mods: Mods::NONE,
        down: true,
    });
    let res = app.perform_a11y(field_id, A11yAction::Press, None).0;
    assert_eq!((res, hits.get()), (A11yResult::Unsupported, (0, 0)));
}

#[test]
fn caught_modal_sibling_panic_rolls_back_background_pane() {
    let (bg_id, boom) = (NodeId::next(), Rc::new(Cell::new(true)));
    let bg = leaf(bg_id, Rc::new(Cell::new("bg")), Rc::default(), true);
    let helper = leaf(NodeId::next(), Rc::new(Cell::new("")), boom, false);
    let hits = bg.hits.clone();
    let pair = Pair(NodeId::next(), bg, helper, true);
    let mut app = App::new(Box::new(Catcher(NodeId::next(), pair)), Theme::light());
    assert!(app.a11y_snapshot().node(bg_id).is_none());
    let fx = app.handle(click());
    assert!(!fx.iter().any(|e| matches!(e, AppEffect::ShowMenu { .. })));
    let res = app.perform_a11y(bg_id, A11yAction::Press, None).0;
    let cmd = app.deliver_to_opener(bg_id, Event::MenuCommand(1)).0;
    assert_eq!(
        (res, cmd.is_handled(), hits.get()),
        (A11yResult::Unsupported, false, (0, 0))
    );
}

#[test]
fn keyed_widget_refreshing_alias_during_event_keeps_its_context_menu() {
    let key = A11yKey::widget("menu-leaf");
    let mut map = NodeIdMap::new();
    let old_id = map.id_for_key(key.clone());
    let (shown, cmds) = (Rc::new(Cell::new(true)), Rc::new(Cell::new(0)));
    let menu = KeyedMenu(key, old_id, shown.clone(), cmds.clone());
    let mut app = App::with_id_map(Box::new(menu), Theme::light(), map);
    shown.set(false);
    let _ = app.update_root(|_, _| ());
    shown.set(true);
    let _ = app.update_root(|_, _| ());
    let fx = app.handle(click());
    let opener = fx.iter().find_map(|e| match e {
        AppEffect::ShowMenu { opener, .. } => *opener,
        _ => None,
    });
    let opener = opener.expect("aliased event-time menu should pass placed()");
    assert_ne!(opener, old_id);
    assert!(app
        .deliver_to_opener(opener, Event::MenuCommand(1))
        .0
        .is_handled());
    assert_eq!(cmds.get(), 1);
}
