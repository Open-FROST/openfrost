use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Event,
    EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Rect, Relations, Role, Size, States,
    TableInfo, TextInfo, Theme, Widget,
};

fn list_and_item(
    ids: (NodeId, NodeId, NodeId),
    x: f32,
    names: (&str, &str),
    states: States,
) -> (A11yNode, A11yNode) {
    let mut list = A11yNode::new(ids.0, Role::List, names.0, Rect::new(x, 0.0, 100.0, 100.0));
    (list.parent, list.children, list.states) = (Some(ids.2), vec![ids.1], states);
    let item_rect = Rect::new(x, 0.0, 100.0, 24.0);
    let mut child = A11yNode::new(ids.1, Role::ListItem, names.1, item_rect);
    child.parent = Some(ids.0);
    (list, child)
}

fn two_lists_snapshot() -> (A11ySnapshot, NodeId, NodeId, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let mut key = |k: &str| ids.id_for_key(A11yKey::widget(k));
    let (root_id, list_a, list_b) = (key("window"), key("list-a"), key("list-b"));
    let (item_a, item_b) = (key("item-a"), key("item-b"));
    let win = Rect::new(0.0, 0.0, 300.0, 200.0);
    let mut root = A11yNode::new(root_id, Role::Window, "Win", win);
    root.children = vec![list_a, list_b];
    let focused = States::FOCUSABLE | States::FOCUSED;
    let (la, ia) = list_and_item((list_a, item_a, root_id), 0.0, ("A", "A1"), focused);
    let (lb, ib) = list_and_item(
        (list_b, item_b, root_id),
        100.0,
        ("B", "B1"),
        States::FOCUSABLE,
    );
    let snap = A11ySnapshot {
        revision: 1,
        root: root_id,
        nodes: vec![root, la, lb, ia, ib],
        focus: Some(list_a),
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    (snap, root_id, list_a, item_a, item_b)
}

fn with_active_desc(base: &A11ySnapshot, target: NodeId) -> A11ySnapshot {
    let mut snap = base.clone();
    snap.nodes[1].relations.active_descendant = Some(target);
    snap.active_descendant = Some(target);
    snap
}

#[test]
fn validation_rejects_unrelated_self_ancestor_and_orphan_active_descendant() {
    let (base, root_id, list_a, item_a, item_b) = two_lists_snapshot();
    base.validate().expect("base valid");
    with_active_desc(&base, item_a)
        .validate()
        .expect("child active_descendant valid");

    let mut valid_owned = with_active_desc(&base, item_b);
    valid_owned.nodes[1].relations.owns.push(item_b);
    valid_owned
        .validate()
        .expect("owned active_descendant valid");

    for bad in [item_b, list_a, root_id] {
        assert!(with_active_desc(&base, bad).validate().is_err());
    }
    assert_active_descendant_focus_and_owns_checks(&base, root_id, item_a, item_b);
}

fn assert_active_descendant_focus_and_owns_checks(
    base: &A11ySnapshot,
    root_id: NodeId,
    item_a: NodeId,
    item_b: NodeId,
) {
    let mut no_focus = base.clone();
    (no_focus.focus, no_focus.active_descendant) = (None, Some(item_a));
    no_focus.nodes[1].states.remove(States::FOCUSED);
    assert!(no_focus.validate().is_err());

    let mut mismatch = base.clone();
    mismatch.active_descendant = Some(item_a);
    assert!(mismatch.validate().is_err());

    let mut one_sided = base.clone();
    one_sided.nodes[1].relations.active_descendant = Some(item_a);
    assert!(one_sided.validate().is_err(), "snapshot field must agree");

    for target in [root_id, item_b] {
        let mut owns_ancestor = with_active_desc(base, target);
        owns_ancestor.nodes[1].relations.owns.push(root_id);
        assert!(owns_ancestor.validate().is_err(), "owning an ancestor");
    }
    let mut owns_only = base.clone();
    owns_only.nodes[1].relations.owns.push(root_id);
    assert!(owns_only.validate().is_err(), "owning an ancestor");
}

fn make_range(value: Option<f64>, min: f64, max: f64, step: f64, text: &str) -> A11yValue {
    A11yValue::Range {
        value,
        min,
        max,
        step,
        text: text.into(),
    }
}

fn make_table_info(rows: usize, cols: usize, row: Option<usize>, col: Option<usize>) -> TableInfo {
    TableInfo {
        rows,
        cols,
        row,
        col,
        row_span: 1,
        col_span: 1,
        sort: None,
    }
}

#[test]
fn validation_rejects_reversed_selection_bad_range_table_overflow_and_geometry() {
    let (base, _, _, _, _) = two_lists_snapshot();
    let mut rev_sel = base.clone();
    rev_sel.nodes[3].text = Some(TextInfo {
        value: "abc".into(),
        selection: (2, 1),
        caret: 1,
        ..TextInfo::default()
    });
    assert!(rev_sel.validate().is_err());

    for val in [
        make_range(Some(5.0), 10.0, 0.0, -1.0, "bad"),
        make_range(Some(12.0), 0.0, 10.0, 1.0, "12"),
    ] {
        let mut snap = base.clone();
        snap.nodes[3].value = Some(val);
        assert!(snap.validate().is_err());
    }
    let mut overflow = base.clone();
    let info = make_table_info(usize::MAX, 1, Some(usize::MAX), Some(0));
    overflow.nodes[3].table_info = Some(info);
    assert!(overflow.validate().is_err());
    assert_eq!(info.spoken_row(), None);
    let mut non_finite = base;
    non_finite.nodes[3].bounds = Rect::new(0.0, 0.0, f32::INFINITY, 20.0);
    assert!(non_finite.validate().is_err());
}

fn with_table_part(base: &A11ySnapshot, role: Role, info: Option<TableInfo>) -> A11ySnapshot {
    let mut snap = base.clone();
    (snap.nodes[3].role, snap.nodes[3].table_info) = (role, info);
    snap
}

fn invalid_table_parts() -> [(Role, Option<TableInfo>); 10] {
    let info = |r, c| make_table_info(10, 3, r, c);
    let bad_span = TableInfo {
        row_span: 0,
        ..info(None, None)
    };
    [
        (Role::Table, None),
        (Role::Cell, None),
        (Role::ColumnHeader, None),
        (Role::RowHeader, None),
        (Role::Cell, Some(info(None, None))),
        (Role::Cell, Some(info(Some(2), None))),
        (Role::Row, Some(info(None, None))),
        (Role::RowHeader, Some(info(None, Some(0)))),
        (Role::ColumnHeader, Some(info(Some(0), None))),
        (Role::Table, Some(bad_span)),
    ]
}

#[test]
fn validation_rejects_an_inverted_range_and_table_parts_without_coordinates() {
    let (base, _, _, _, _) = two_lists_snapshot();
    let mut inverted = base.clone();
    inverted.nodes[3].value = Some(make_range(None, 10.0, 0.0, 1.0, "Unknown"));
    assert!(inverted.validate().is_err());

    let valid_cell = make_table_info(10, 3, Some(2), Some(1));
    with_table_part(&base, Role::Cell, Some(valid_cell))
        .validate()
        .expect("cell with both coordinates is valid");
    with_table_part(&base, Role::Row, None)
        .validate()
        .expect("list row needs no table metadata");
    for (role, table_info) in invalid_table_parts() {
        assert!(with_table_part(&base, role, table_info).validate().is_err());
    }
}

#[test]
fn validation_rejects_unnamed_controls_conflicting_states_and_non_focusable_focus() {
    let (base, _, _, _, _) = two_lists_snapshot();

    let mut unnamed_btn = base.clone();
    unnamed_btn.nodes[3].role = Role::Button;
    unnamed_btn.nodes[3].name = "   ".into();
    assert!(unnamed_btn.validate().is_err());

    let mut empty_text = base.clone();
    empty_text.nodes[3].role = Role::Text;
    empty_text.nodes[3].name.clear();
    empty_text
        .validate()
        .expect("Role::Text may have empty name");

    let mut conflict = base.clone();
    conflict.nodes[3].states = States::EXPANDED | States::COLLAPSED;
    assert!(conflict.validate().is_err());

    let mut not_focusable = base;
    not_focusable.nodes[1].states = States::FOCUSED;
    assert!(not_focusable.validate().is_err());
}

struct StaleChildrenAndBadActiveWidget {
    id: NodeId,
    other_id: NodeId,
}

impl Widget for StaleChildrenAndBadActiveWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 40.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::List,
            "Mine",
            Rect::new(0.0, 0.0, 100.0, 20.0),
        );
        node.states = States::FOCUSABLE;
        node.children.push(NodeId::next());
        node.relations = Relations {
            active_descendant: Some(self.other_id),
            labelled_by: vec![NodeId::next()],
            owns: vec![self.id],
            ..Relations::default()
        };
        let other = A11yNode::new(
            self.other_id,
            Role::Button,
            "Unrelated",
            Rect::new(0.0, 20.0, 100.0, 20.0),
        );
        b.add_leaf(node);
        b.add_leaf(other);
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
fn builder_clears_stale_children_and_app_filters_unrelated_active_descendant() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("list"));
    let other_id = ids.id_for_key(A11yKey::widget("other"));
    let mut app = App::with_id_map(
        Box::new(StaleChildrenAndBadActiveWidget { id, other_id }),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(200.0, 100.0), 1.0);
    assert!(app.set_focus(Some(id)).0);
    let snap = app.a11y_snapshot();
    assert!(snap.node(id).unwrap().children.is_empty());
    assert_eq!(snap.active_descendant, None);
    assert_eq!(snap.node(id).unwrap().relations.active_descendant, None);
    snap.validate()
        .expect("App publishes a tree its own validator accepts");
}
