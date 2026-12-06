//! These tests hold the contract a platform bridge relies on. Each pending event names a node in
//! the published snapshot, except `Destroyed`, and each published snapshot validates.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{CompositeList, ModalOverlay, Pinger, TestBox, TestButton};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yNode, A11yResult, A11ySnapshot, A11yValue,
    App, Column, Event, EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Rect,
    Role, Size, States, TableInfo, Theme, Widget,
};

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn event_node(ev: &A11yEvent) -> Option<NodeId> {
    match ev {
        A11yEvent::FocusChanged(id)
        | A11yEvent::NameChanged(id)
        | A11yEvent::ValueChanged(id)
        | A11yEvent::StateChanged(id)
        | A11yEvent::SelectionChanged(id)
        | A11yEvent::Created(id)
        | A11yEvent::Reordered(id)
        | A11yEvent::RowExpanded(id)
        | A11yEvent::RowCollapsed(id) => Some(*id),
        A11yEvent::ActiveDescendantChanged { container, .. } => Some(*container),
        A11yEvent::TextChanged { id, .. }
        | A11yEvent::CaretChanged { id, .. }
        | A11yEvent::SelectionTextChanged { id, .. }
        | A11yEvent::CompositionUpdated { id, .. }
        | A11yEvent::CompositionCommitted { id, .. } => Some(*id),
        A11yEvent::Destroyed(_) | A11yEvent::Announcement(_) => None,
    }
}

fn assert_bridge_contract(snap: &A11ySnapshot) {
    snap.validate().expect("published snapshot validates");
    for ev in &snap.events {
        if let Some(id) = event_node(ev) {
            assert!(
                snap.node(id).is_some(),
                "{ev:?} names a node outside the tree"
            );
        }
    }
}

#[test]
fn explicit_events_from_a_returning_widget_name_its_live_alias() {
    let mut ids = NodeIdMap::new();
    let (bg_id, dlg_id, ping_id) = (
        ids.id_for_key(A11yKey::widget("bg")),
        ids.id_for_key(A11yKey::widget("dlg")),
        ids.id_for_key(A11yKey::widget("ping")),
    );
    let presses = Rc::new(RefCell::new(0));
    let overlay = ModalOverlay::new(
        NodeId::next(),
        dlg_id,
        Rc::new(RefCell::new(true)),
        TestButton::new(bg_id, "Opener", Size::new(80.0, 32.0), presses),
        Pinger::new(ping_id),
    )
    .with_opener(bg_id);
    let mut app = App::with_id_map(Box::new(overlay), Theme::light(), ids);
    app.resize(Size::new(240.0, 160.0), 1.0);
    app.handle(key_down(Key::Escape));
    app.handle(key_down(Key::Char('o')));
    let live = app
        .a11y_snapshot()
        .focus
        .expect("reopened dialog focuses the pinger");
    assert_ne!(
        live, ping_id,
        "the retired id stays unpublished until release"
    );
    let _ = app.take_a11y_events();

    app.handle(key_down(Key::Enter));
    let snap = app.a11y_snapshot();
    assert_eq!(snap.events, vec![A11yEvent::StateChanged(live)]);
    assert_bridge_contract(&snap);
    assert_eq!(
        app.id_for_key(A11yKey::widget("ping")),
        live,
        "a rebuild through the key keeps the published identity"
    );
}

/// `GrowingTable` publishes a virtual table whose logical row count lives outside the widget.
struct GrowingTable {
    id: NodeId,
    rows: Rc<RefCell<usize>>,
}

impl Widget for GrowingTable {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(200.0, 100.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut table = A11yNode::new(
            self.id,
            Role::Table,
            "History",
            b.bounds(Size::new(200.0, 100.0)),
        );
        table.table_info = Some(TableInfo {
            rows: *self.rows.borrow(),
            cols: 3,
            row: None,
            col: None,
            row_span: 1,
            col_span: 1,
            sort: None,
        });
        Some(b.add_leaf(table))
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

/// `ClippedPair` adds two leaves inside a 10-point clip, one claiming a wider clip of its own and
/// one a narrower clip.
struct ClippedPair {
    wide: NodeId,
    narrow: NodeId,
}

impl Widget for ClippedPair {
    fn id(&self) -> NodeId {
        self.wide
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 100.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.with_clip(Rect::new(0.0, 0.0, 10.0, 10.0), |b| {
            for (id, clip) in [
                (self.wide, Rect::new(0.0, 0.0, 100.0, 100.0)),
                (self.narrow, Rect::new(2.0, 2.0, 4.0, 4.0)),
            ] {
                let mut node = A11yNode::new(id, Role::Text, "", Rect::new(0.0, 0.0, 50.0, 50.0));
                node.clip = Some(clip);
                b.add_leaf(node);
            }
        });
        None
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

/// `LoopedModal` publishes a modal node below two nodes whose parent links point at each other.
struct LoopedModal {
    ids: [NodeId; 3],
}

impl Widget for LoopedModal {
    fn id(&self) -> NodeId {
        self.ids[0]
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 100.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let [a, c, modal] = self.ids;
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        b.add_leaf(A11yNode::new(c, Role::Group, "C", rect));
        b.with_node(A11yNode::new(a, Role::Group, "A", rect), |b| {
            let mut dialog = A11yNode::new(modal, Role::Dialog, "Approve", rect);
            dialog.states = States::MODAL;
            b.add_leaf(dialog);
        });
        b.node_mut(a).unwrap().parent = Some(c);
        b.node_mut(c).unwrap().parent = Some(a);
        None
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

/// `OwningModal` publishes a list whose active item stays behind a dialog nested in the list,
/// and a popup outside the dialog that the dialog owns.
struct OwningModal {
    ids: [NodeId; 4],
}

impl Widget for OwningModal {
    fn id(&self) -> NodeId {
        self.ids[0]
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 100.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let [list, item, dialog, popup] = self.ids;
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        let mut list_node = A11yNode::new(list, Role::List, "Signers", rect);
        list_node.relations.active_descendant = Some(item);
        b.with_node(list_node, |b| {
            b.add_leaf(A11yNode::new(item, Role::ListItem, "Office Pi", rect));
            let mut modal = A11yNode::new(dialog, Role::Dialog, "Approve", rect);
            modal.states = States::MODAL;
            modal.relations.owns.push(popup);
            b.add_leaf(modal);
        });
        b.add_leaf(A11yNode::new(popup, Role::Menu, "Choices", rect));
        None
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

#[test]
fn a_modal_keeps_what_it_owns_and_hides_what_an_ancestor_points_at() {
    let ids = [
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
    ];
    let [list, item, _, popup] = ids;
    let app = App::new(Box::new(OwningModal { ids }), Theme::light());
    let snap = app.a11y_snapshot();
    assert!(snap
        .node(item)
        .unwrap()
        .states
        .contains(States::INACCESSIBLE));
    assert_eq!(snap.node(list).unwrap().relations.active_descendant, None);
    assert!(!snap
        .node(popup)
        .unwrap()
        .states
        .contains(States::INACCESSIBLE));
    assert_bridge_contract(&snap);
}

#[test]
fn a_parent_loop_above_a_modal_still_publishes() {
    let ids = [NodeId::next(), NodeId::next(), NodeId::next()];
    let app = App::new(Box::new(LoopedModal { ids }), Theme::light());
    assert!(
        app.a11y_snapshot().validate().is_err(),
        "the loop is a widget bug"
    );
}

#[test]
fn a_node_clip_only_narrows_the_clip_around_it() {
    let (wide, narrow) = (NodeId::next(), NodeId::next());
    let app = App::new(Box::new(ClippedPair { wide, narrow }), Theme::light());
    let snap = app.a11y_snapshot();
    assert_eq!(
        snap.node(wide).unwrap().clip,
        Some(Rect::new(0.0, 0.0, 10.0, 10.0))
    );
    assert_eq!(
        snap.node(narrow).unwrap().clip,
        Some(Rect::new(2.0, 2.0, 4.0, 4.0))
    );
}

#[test]
fn a_table_whose_row_count_changes_reports_reordered() {
    let (id, rows) = (NodeId::next(), Rc::new(RefCell::new(100)));
    let table = GrowingTable {
        id,
        rows: rows.clone(),
    };
    let mut app = App::new(Box::new(table), Theme::light());
    let _ = app.take_a11y_events();
    *rows.borrow_mut() = 101;
    let _ = app.update_root(|_, _| ());
    let snap = app.a11y_snapshot();
    assert_eq!(snap.events, vec![A11yEvent::Reordered(id)]);
    assert_bridge_contract(&snap);
}

#[test]
fn a_focus_move_names_the_node_that_lost_focus() {
    let (first, second) = (NodeId::next(), NodeId::next());
    let button =
        |id, name| TestButton::new(id, name, Size::new(80.0, 32.0), Rc::new(RefCell::new(0)));
    let root = Column::new()
        .push(button(first, "Sign"))
        .push(button(second, "Cancel"));
    let mut app = App::new(Box::new(root), Theme::light());
    app.handle(key_down(Key::Tab));
    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Tab));
    let snap = app.a11y_snapshot();
    assert_eq!(
        snap.events,
        vec![
            A11yEvent::StateChanged(first),
            A11yEvent::FocusChanged(second)
        ]
    );
    assert_bridge_contract(&snap);
}

#[test]
fn a_widget_cannot_claim_lifecycle_or_focus_events() {
    let id = NodeId::next();
    let mut app = App::new(Box::new(Pinger::new(id)), Theme::light());
    app.handle(key_down(Key::Tab));
    let _ = app.take_a11y_events();
    let before = app.a11y_snapshot().revision;

    app.handle(key_down(Key::Char('x')));
    let snap = app.a11y_snapshot();
    assert!(snap.events.is_empty(), "claimed events: {:?}", snap.events);
    assert_eq!(snap.revision, before);
    assert_bridge_contract(&snap);
}

#[test]
fn the_synthetic_window_keeps_out_of_the_application_keys() {
    let mut app = App::new(
        Box::new(TestBox::fill(NodeId::next(), "Body")),
        Theme::light(),
    );
    let window = app.a11y_snapshot().root;
    let main_id = app.id_for_key(A11yKey::widget("window"));
    assert_ne!(main_id, window);

    let main = Column::new()
        .with_id(main_id)
        .with_a11y(Role::Main, "Workspace")
        .push(TestBox::fill(NodeId::next(), "Body"));
    let _ = app.set_root(Box::new(main));
    let snap = app.a11y_snapshot();
    assert_eq!(snap.root, window);
    assert_eq!(snap.node(window).unwrap().role, Role::Window);
    assert_bridge_contract(&snap);
}

#[test]
fn an_inner_modal_leaves_its_outer_dialog_without_actions() {
    let mut ids = NodeIdMap::new();
    let (outer_id, inner_id, mid_id) = (
        ids.id_for_key(A11yKey::widget("outer")),
        ids.id_for_key(A11yKey::widget("inner")),
        ids.id_for_key(A11yKey::widget("mid")),
    );
    let presses = Rc::new(RefCell::new(0));
    let button = |id, name| TestButton::new(id, name, Size::new(80.0, 32.0), presses.clone());
    let outer_open = Rc::new(RefCell::new(true));
    let inner = ModalOverlay::new(
        NodeId::next(),
        inner_id,
        Rc::new(RefCell::new(true)),
        button(mid_id, "Review"),
        button(NodeId::next(), "Confirm"),
    );
    let outer = ModalOverlay::new(
        NodeId::next(),
        outer_id,
        outer_open.clone(),
        button(NodeId::next(), "Send"),
        inner,
    );
    let mut app = App::with_id_map(Box::new(outer), Theme::light(), ids);
    app.resize(Size::new(240.0, 160.0), 1.0);
    let snap = app.a11y_snapshot();
    assert_bridge_contract(&snap);
    assert!(snap.node(outer_id).unwrap().actions.is_empty());
    assert!(snap.node(inner_id).unwrap().actions.cancel);
    assert!(snap
        .node(mid_id)
        .unwrap()
        .states
        .contains(States::INACCESSIBLE));

    let (result, _) = app.perform_a11y(outer_id, A11yAction::Cancel, None);
    assert_ne!(result, A11yResult::Handled);
    assert!(*outer_open.borrow(), "the outer dialog stays open");
}

#[test]
fn destroying_a_focused_composite_names_it_only_in_destroyed() {
    let list_id = NodeId::next();
    let list = CompositeList::new(list_id, "Signers", vec![(1, "Office Pi"), (2, "Phone")]);
    let mut app = App::new(Box::new(list), Theme::light());
    app.resize(Size::new(240.0, 160.0), 1.0);
    app.handle(key_down(Key::Tab));
    assert!(app.a11y_snapshot().active_descendant.is_some());
    let _ = app.take_a11y_events();

    let _ = app.set_root(Box::new(TestBox::fill(NodeId::next(), "Empty")));
    let snap = app.a11y_snapshot();
    assert!(snap.events.contains(&A11yEvent::Destroyed(list_id)));
    assert_bridge_contract(&snap);
}

struct SingleRowModel;

impl ofw_ui::widgets::table::TableModel for SingleRowModel {
    fn rows(&self) -> usize {
        1
    }
    fn revision(&self) -> u64 {
        0
    }
    fn row_key(&self, _row: usize) -> u64 {
        1
    }
    fn cell(&self, _row: usize, _col: usize) -> String {
        "Signer 1".into()
    }
    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

#[test]
fn scroll_to_row_only_runs_on_tables_and_keeps_the_bridge_contract() {
    let cols = vec![ofw_ui::widgets::table::Column {
        title: "Name".into(),
        width: 120.0,
        min_width: 40.0,
        align: ofw_ui::widgets::table::Align::Left,
        sortable: false,
    }];
    let table = ofw_ui::widgets::table::Table::new(cols, Box::new(SingleRowModel));
    let mut app = App::new(Box::new(table), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let snap = app.a11y_snapshot();
    let row = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Row && n.table_info.is_some())
        .expect("data row");
    assert!(row.actions.scroll_to);
    assert_eq!(
        app.perform_a11y(row.id, A11yAction::ScrollToRow(0), None).0,
        A11yResult::Unsupported
    );
    let tid = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Table)
        .expect("table")
        .id;
    assert_eq!(
        app.perform_a11y(tid, A11yAction::ScrollToRow(0), None).0,
        A11yResult::Handled
    );
    assert_bridge_contract(&app.a11y_snapshot());
}
