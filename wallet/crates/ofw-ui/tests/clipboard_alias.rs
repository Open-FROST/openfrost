//! These tests verify that a clipboard write from a widget that was secure before an update stays
//! blocked when the update retires the widget's id and publishes it under an alias.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

const SECRET: &str = "correct horse battery staple";

type SharedRole = Rc<RefCell<Role>>;
type SharedFx = Rc<RefCell<Vec<AppEffect>>>;

struct RoleField {
    id: NodeId,
    role: SharedRole,
    queued: SharedFx,
}

impl RoleField {
    fn new(role: Role) -> (RoleField, SharedRole, SharedFx) {
        let field = RoleField {
            id: NodeId::next(),
            role: Rc::new(RefCell::new(role)),
            queued: Rc::new(RefCell::new(Vec::new())),
        };
        let (role, queued) = (field.role.clone(), field.queued.clone());
        (field, role, queued)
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

#[test]
fn secure_field_retired_and_aliased_in_one_update_cannot_queue_clipboard() {
    let (plain, _, _) = RoleField::new(Role::TextField);
    let (sec, role, queued) = RoleField::new(Role::SecureTextField);
    let (plain_id, raw) = (plain.id, sec.id);
    let mut app = App::new(
        Box::new(Column::new().push(plain).push(sec)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(plain_id)).0);
    let before = app.a11y_snapshot();
    assert!(before
        .node(raw)
        .is_some_and(|n| n.role == Role::SecureTextField));

    let fx = app.update_root(|_, id_map| {
        assert!(id_map.retire(raw));
        *role.borrow_mut() = Role::TextField;
        queued
            .borrow_mut()
            .push(AppEffect::Clipboard(SECRET.into()));
    });
    assert_eq!(app.focus(), Some(plain_id));
    assert!(app.a11y_snapshot().node(raw).is_none());
    assert!(!fx.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
}
