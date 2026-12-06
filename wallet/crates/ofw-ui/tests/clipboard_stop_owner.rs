//! These tests verify that a widget whose focus stop is a secure field stays secure when a child
//! publishes that field. Keys for the stop go to the widget that declares it.

mod publisher_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Role, Size, Theme, Widget,
};
use publisher_support::{
    field, node, plain, queue_secret, shared, writes_clipboard, Field, Shared, Slot, PART_SIZE,
    SECRET,
};

/// `Owner` declares `stop` as its focus stop, but its child publishes the stop's node through
/// `build_child`. It writes `SECRET` on every event it gets and drains its queue.
struct Owner {
    id: NodeId,
    stop: NodeId,
    queued: Shared<Vec<AppEffect>>,
    child: Field,
}

impl Widget for Owner {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.stop]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.with_node(node(self.id, Role::Group, b), |b| {
            let _ = b.build_child(&self.child);
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

/// `owner_app` mounts a quiet focused plain field and an `Owner` whose stop takes the id of a
/// widget key. It returns the owner's id and queue.
fn owner_app() -> (App, NodeId, Shared<Vec<AppEffect>>) {
    let mut id_map = NodeIdMap::new();
    let stop = id_map.id_for_key(A11yKey::widget("pw"));
    let owner = Owner {
        id: NodeId::next(),
        stop,
        queued: shared(Vec::new()),
        child: field(Slot::Id(stop)),
    };
    let (id, queued) = (owner.id, owner.queued.clone());
    let quiet = plain(false);
    let focus = quiet.id;
    let root = Column::new().push(quiet).push(owner);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), id_map);
    assert!(app.set_focus(Some(focus)).0);
    (app, id, queued)
}

#[test]
fn owner_of_a_secure_stop_its_child_publishes_cannot_write_from_its_queue() {
    let (mut app, _, queued) = owner_app();
    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn owner_of_a_secure_stop_its_child_publishes_cannot_write_through_deliver_to() {
    let (mut app, id, _) = owner_app();
    let (handled, fx) = app.deliver_to(id, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}
