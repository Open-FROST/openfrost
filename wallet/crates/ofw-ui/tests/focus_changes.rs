//! These tests verify that `App::focus_changes` counts every focus move and every published turn of
//! the focused node to or from `SecureTextField`.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

struct RoleField {
    id: NodeId,
    role: Rc<RefCell<Role>>,
}

impl RoleField {
    fn new() -> (RoleField, NodeId, Rc<RefCell<Role>>) {
        let role = Rc::new(RefCell::new(Role::TextField));
        let id = NodeId::next();
        let field = RoleField {
            id,
            role: role.clone(),
        };
        (field, id, role)
    }
}

impl Widget for RoleField {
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
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let role = *self.role.borrow();
        let mut node = A11yNode::new(self.id, role, "Field", b.bounds(Size::new(120.0, 32.0)));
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

fn two_fields() -> (App, NodeId, NodeId, Rc<RefCell<Role>>, Rc<RefCell<Role>>) {
    let (a, a_id, a_role) = RoleField::new();
    let (b, b_id, b_role) = RoleField::new();
    let app = App::new(Box::new(Column::new().push(a).push(b)), Theme::light());
    (app, a_id, b_id, a_role, b_role)
}

#[test]
fn focus_changes_grows_on_every_move_and_return() {
    let (mut app, a, b, _, _) = two_fields();
    let mut seen = vec![app.focus_changes()];
    assert!(app.set_focus(Some(a)).0);
    seen.push(app.focus_changes());
    assert!(app.set_focus(Some(b)).0);
    seen.push(app.focus_changes());
    assert!(app.set_focus(Some(a)).0);
    seen.push(app.focus_changes());
    let tab = Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    };
    let _ = app.handle(tab);
    assert_eq!(app.focus(), Some(b));
    seen.push(app.focus_changes());
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");

    let steady = app.focus_changes();
    let _ = app.handle(Event::Text("x".into()));
    assert!(!app.set_focus(Some(b)).0);
    assert_eq!(app.focus_changes(), steady);
}

#[test]
fn focus_changes_grows_when_the_focused_node_turns_secure_or_plain() {
    let (mut app, a, _, a_role, b_role) = two_fields();
    assert!(app.set_focus(Some(a)).0);
    let start = app.focus_changes();

    *b_role.borrow_mut() = Role::SecureTextField;
    let _ = app.update_root(|_, _| ());
    assert_eq!(app.focus_changes(), start);

    *a_role.borrow_mut() = Role::SecureTextField;
    let _ = app.update_root(|_, _| ());
    let secure = app.focus_changes();
    assert!(secure > start);

    *a_role.borrow_mut() = Role::TextField;
    let _ = app.update_root(|_, _| ());
    assert!(app.focus_changes() > secure);
    assert_eq!(app.focus(), Some(a));
}
