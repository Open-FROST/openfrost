mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{ModalOverlay, TestButton};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yNode, A11yResult, A11ySnapshot, A11yValue,
    App, Column, Event, EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Rect,
    Role, Size, States, Theme, Widget,
};

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

struct VirtualWindow {
    id: NodeId,
    offset: usize,
    size: Size,
}

impl Widget for VirtualWindow {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = max;
        max
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Key {
                key: Key::PageDown,
                down: true,
                ..
            } => {
                self.offset = 10;
                cx.request_redraw();
                Handled::Yes
            }
            Event::Key {
                key: Key::PageUp,
                down: true,
                ..
            } => {
                self.offset = 0;
                cx.request_redraw();
                Handled::Yes
            }
            _ => Handled::No,
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let table = A11yNode::new(self.id, Role::Table, "Tx", b.bounds(self.size));
        Some(b.with_node(table, |b| {
            for row_idx in self.offset..(self.offset + 2) {
                let row_id = b.id_for_key(A11yKey::model("row", row_idx as u64));
                let rect = Rect::new(0.0, 0.0, self.size.w, 24.0);
                b.add_leaf(A11yNode::new(
                    row_id,
                    Role::Row,
                    format!("Row {row_idx}"),
                    rect,
                ));
            }
        }))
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

struct RebuildingHost {
    id: NodeId,
    child: Box<dyn Widget>,
    presses: Rc<RefCell<usize>>,
}

impl Widget for RebuildingHost {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.child.paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Char('u'),
                down: true,
                ..
            }
        ) {
            let btn_id = cx.id_for_key(A11yKey::widget("rebuilt-btn"));
            self.child = Box::new(TestButton::new(
                btn_id,
                "Sign",
                Size::new(100.0, 32.0),
                self.presses.clone(),
            ));
            cx.request_layout();
            return Handled::Yes;
        }
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(self.child.as_ref())
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.child.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}

#[test]
fn virtual_row_reclaims_persistent_id_after_bridge_release() {
    let mut ids = NodeIdMap::new();
    let table_id = ids.id_for_key(A11yKey::widget("table"));
    let mut app = App::with_id_map(
        Box::new(VirtualWindow {
            id: table_id,
            offset: 0,
            size: Size::ZERO,
        }),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(300.0, 120.0), 1.0);
    let initial_rows = app.a11y_snapshot().node(table_id).unwrap().children.clone();
    assert_eq!(initial_rows.len(), 2);

    app.handle(key_down(Key::PageDown));
    let destroyed: Vec<NodeId> = app
        .a11y_snapshot()
        .events
        .iter()
        .filter_map(|e| match e {
            A11yEvent::Destroyed(id) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(destroyed, initial_rows);
    app.release_destroyed_a11y(&destroyed);

    app.handle(key_down(Key::PageUp));
    let restored_rows = app.a11y_snapshot().node(table_id).unwrap().children.clone();
    assert_eq!(restored_rows, initial_rows);
}

#[test]
fn reopening_retained_modal_before_release_never_republishes_retired_ids() {
    let mut ids = NodeIdMap::new();
    let (bg_id, dlg_id, ok_id) = (
        ids.id_for_key(A11yKey::widget("bg")),
        ids.id_for_key(A11yKey::widget("dlg")),
        ids.id_for_key(A11yKey::widget("ok")),
    );
    let open = Rc::new(RefCell::new(true));
    let presses = Rc::new(RefCell::new(0));
    let overlay = ModalOverlay::new(
        NodeId::next(),
        dlg_id,
        open,
        TestButton::new(bg_id, "Opener", Size::new(80.0, 32.0), presses.clone()),
        TestButton::new(ok_id, "Confirm", Size::new(80.0, 32.0), presses.clone()),
    )
    .with_opener(bg_id);
    let mut app = App::with_id_map(Box::new(overlay), Theme::light(), ids);
    app.resize(Size::new(240.0, 160.0), 1.0);
    app.handle(key_down(Key::Escape));
    assert_eq!(app.focus(), Some(bg_id));

    app.handle(key_down(Key::Char('o')));
    let reopened = app.a11y_snapshot();
    reopened.validate().expect("reopened modal snapshot valid");
    assert!(reopened.node(dlg_id).is_none(), "retired dialog id reused");
    assert!(reopened.node(ok_id).is_none(), "retired child id reused");
    let live_ok = reopened.focus.expect("reopened modal focuses confirm");
    assert_ne!(live_ok, ok_id);
    assert_eq!(
        app.perform_a11y(live_ok, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert_eq!(*presses.borrow(), 1);

    app.handle(key_down(Key::Escape));
    app.release_destroyed_a11y(&[dlg_id, ok_id]);
    app.handle(key_down(Key::Char('o')));
    let third = app.a11y_snapshot();
    assert!(third.node(dlg_id).is_some());
    assert_eq!(third.focus, Some(ok_id));
}

#[test]
fn application_window_key_does_not_collide_and_cyclic_dump_terminates() {
    let mut ids = NodeIdMap::new();
    let main_id = ids.id_for_key(A11yKey::widget("window"));
    let btn_id = ids.id_for_key(A11yKey::widget("go"));
    let root = Column::new()
        .with_id(main_id)
        .with_a11y(Role::Main, "Workspace")
        .push(TestButton::new(
            btn_id,
            "Go",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(240.0, 160.0), 1.0);
    let s1 = app.a11y_snapshot();
    s1.validate().expect("snapshot must avoid window collision");
    assert_ne!(s1.root, main_id);
    assert_eq!(s1.node(s1.root).unwrap().role, Role::Window);
    assert_eq!(s1.node(main_id).unwrap().parent, Some(s1.root));
    assert!(s1.dump().contains("Window"));

    app.handle(key_down(Key::Tab));
    assert_eq!(app.a11y_snapshot().root, s1.root);

    let mut cyclic = A11ySnapshot {
        revision: 1,
        root: btn_id,
        nodes: vec![A11yNode::new(
            btn_id,
            Role::Window,
            "Loop",
            Rect::new(0.0, 0.0, 10.0, 10.0),
        )],
        focus: None,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    cyclic.nodes[0].children.push(btn_id);
    assert!(cyclic.dump().contains("Loop"));
}

#[test]
fn focus_survives_widget_tree_rebuild_with_same_persistent_key() {
    let mut ids = NodeIdMap::new();
    let btn_id = ids.id_for_key(A11yKey::widget("rebuilt-btn"));
    let presses = Rc::new(RefCell::new(0));
    let host = RebuildingHost {
        id: NodeId::next(),
        child: Box::new(TestButton::new(
            btn_id,
            "Sign",
            Size::new(100.0, 32.0),
            presses.clone(),
        )),
        presses: presses.clone(),
    };
    let mut app = App::with_id_map(Box::new(host), Theme::light(), ids);
    app.resize(Size::new(240.0, 120.0), 1.0);
    app.handle(key_down(Key::Tab));
    assert_eq!(app.focus(), Some(btn_id));
    let rev_before = app.a11y_snapshot().revision;

    app.handle(key_down(Key::Char('u')));
    assert_eq!(app.focus(), Some(btn_id));
    let s_after = app.a11y_snapshot();
    assert_eq!(s_after.revision, rev_before);
    assert_eq!(s_after.focus, Some(btn_id));
    assert!(s_after
        .node(btn_id)
        .unwrap()
        .states
        .contains(States::FOCUSED));

    let same_id = app.id_for_key(A11yKey::widget("rebuilt-btn"));
    assert_eq!(same_id, btn_id);
    let fresh_root = Column::new().push(TestButton::new(
        same_id,
        "Sign",
        Size::new(100.0, 32.0),
        presses.clone(),
    ));
    let _ = app.set_root(Box::new(fresh_root));
    assert_eq!(app.focus(), Some(btn_id));
    assert_eq!(app.a11y_snapshot().focus, Some(btn_id));
    app.handle(key_down(Key::Enter));
    assert_eq!(*presses.borrow(), 1);
}
