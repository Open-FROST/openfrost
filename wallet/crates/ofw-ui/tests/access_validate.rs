use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Event,
    EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Rect, Relations, Role, Size, States,
    TableInfo, TextInfo, Theme, Widget,
};

fn two_lists_snapshot() -> (A11ySnapshot, NodeId, NodeId, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let root_id = ids.id_for_key(A11yKey::widget("window"));
    let list_a = ids.id_for_key(A11yKey::widget("list-a"));
    let list_b = ids.id_for_key(A11yKey::widget("list-b"));
    let item_a = ids.id_for_key(A11yKey::widget("item-a"));
    let item_b = ids.id_for_key(A11yKey::widget("item-b"));

    let mut root = A11yNode::new(
        root_id,
        Role::Window,
        "Win",
        Rect::new(0.0, 0.0, 300.0, 200.0),
    );
    root.children = vec![list_a, list_b];

    let mut la = A11yNode::new(list_a, Role::List, "A", Rect::new(0.0, 0.0, 100.0, 100.0));
    la.parent = Some(root_id);
    la.children = vec![item_a];
    la.states = States::FOCUSABLE | States::FOCUSED;

    let mut lb = A11yNode::new(list_b, Role::List, "B", Rect::new(100.0, 0.0, 100.0, 100.0));
    lb.parent = Some(root_id);
    lb.children = vec![item_b];
    lb.states = States::FOCUSABLE;

    let mut ia = A11yNode::new(
        item_a,
        Role::ListItem,
        "A1",
        Rect::new(0.0, 0.0, 100.0, 24.0),
    );
    ia.parent = Some(list_a);

    let mut ib = A11yNode::new(
        item_b,
        Role::ListItem,
        "B1",
        Rect::new(100.0, 0.0, 100.0, 24.0),
    );
    ib.parent = Some(list_b);

    let snap = A11ySnapshot {
        revision: 1,
        root: root_id,
        nodes: vec![root, la, lb, ia, ib],
        focus: Some(list_a),
        active_descendant: None,
        events: Vec::new(),
    };
    (snap, root_id, list_a, item_a, item_b)
}

#[test]
fn validation_rejects_unrelated_self_ancestor_and_orphan_active_descendant() {
    let (base, root_id, list_a, item_a, item_b) = two_lists_snapshot();
    base.validate().expect("base valid");

    let mut valid_desc = base.clone();
    valid_desc.nodes[1].relations.active_descendant = Some(item_a);
    valid_desc.active_descendant = Some(item_a);
    valid_desc
        .validate()
        .expect("child active_descendant valid");

    let mut valid_owned = base.clone();
    valid_owned.nodes[1].relations.owns.push(item_b);
    valid_owned.nodes[1].relations.active_descendant = Some(item_b);
    valid_owned.active_descendant = Some(item_b);
    valid_owned
        .validate()
        .expect("owned active_descendant valid");

    let mut unrelated = base.clone();
    unrelated.nodes[1].relations.active_descendant = Some(item_b);
    unrelated.active_descendant = Some(item_b);
    assert!(unrelated.validate().is_err());

    let mut self_ref = base.clone();
    self_ref.nodes[1].relations.active_descendant = Some(list_a);
    self_ref.active_descendant = Some(list_a);
    assert!(self_ref.validate().is_err());

    let mut ancestor = base.clone();
    ancestor.nodes[1].relations.active_descendant = Some(root_id);
    ancestor.active_descendant = Some(root_id);
    assert!(ancestor.validate().is_err());

    let mut no_focus = base.clone();
    no_focus.focus = None;
    no_focus.nodes[1].states.remove(States::FOCUSED);
    no_focus.active_descendant = Some(item_a);
    assert!(no_focus.validate().is_err());

    let mut mismatch = base.clone();
    mismatch.active_descendant = Some(item_a);
    assert!(mismatch.validate().is_err());

    let mut one_sided = base.clone();
    one_sided.nodes[1].relations.active_descendant = Some(item_a);
    assert!(
        one_sided.validate().is_err(),
        "the snapshot field must agree"
    );

    for target in [root_id, item_b] {
        let mut owns_ancestor = base.clone();
        owns_ancestor.nodes[1].relations.owns.push(root_id);
        owns_ancestor.nodes[1].relations.active_descendant = Some(target);
        owns_ancestor.active_descendant = Some(target);
        assert!(owns_ancestor.validate().is_err(), "owning an ancestor");
    }

    // The owns edge alone, with no active descendant, is what fails here.
    let mut owns_only = base;
    owns_only.nodes[1].relations.owns.push(root_id);
    assert!(owns_only.validate().is_err(), "owning an ancestor");
}

#[test]
fn validation_rejects_reversed_selection_bad_range_table_overflow_and_geometry() {
    let (base, _, _, _, _) = two_lists_snapshot();

    let mut rev_sel = base.clone();
    rev_sel.nodes[3].text = Some(TextInfo {
        value: "abc".into(),
        selection: (2, 1),
        caret: 1,
        marked_range: None,
        attributes: Vec::new(),
        char_bounds: Vec::new(),
    });
    assert!(rev_sel.validate().is_err());

    let mut bad_range = base.clone();
    bad_range.nodes[3].value = Some(A11yValue::Range {
        value: Some(5.0),
        min: 10.0,
        max: 0.0,
        step: -1.0,
        text: "bad".into(),
    });
    assert!(bad_range.validate().is_err());

    let mut out_of_range = base.clone();
    out_of_range.nodes[3].value = Some(A11yValue::Range {
        value: Some(12.0),
        min: 0.0,
        max: 10.0,
        step: 1.0,
        text: "12".into(),
    });
    assert!(out_of_range.validate().is_err());

    let mut overflow_table = base.clone();
    overflow_table.nodes[3].table_info = Some(TableInfo {
        rows: usize::MAX,
        cols: 1,
        row: Some(usize::MAX),
        col: Some(0),
        row_span: 1,
        col_span: 1,
        sort: None,
    });
    assert!(overflow_table.validate().is_err());
    assert_eq!(
        overflow_table.nodes[3].table_info.unwrap().spoken_row(),
        None
    );

    let mut non_finite_bounds = base;
    non_finite_bounds.nodes[3].bounds = Rect::new(0.0, 0.0, f32::INFINITY, 20.0);
    assert!(non_finite_bounds.validate().is_err());
}

#[test]
fn validation_rejects_an_inverted_range_and_table_parts_without_coordinates() {
    let (base, _, _, _, _) = two_lists_snapshot();
    let mut inverted = base.clone();
    inverted.nodes[3].value = Some(A11yValue::Range {
        value: None,
        min: 10.0,
        max: 0.0,
        step: 1.0,
        text: "Unknown".into(),
    });
    assert!(inverted.validate().is_err());

    let info = |row, col| TableInfo {
        rows: 10,
        cols: 3,
        row,
        col,
        row_span: 1,
        col_span: 1,
        sort: None,
    };
    let with_part = |role, table_info| {
        let mut snap = base.clone();
        snap.nodes[3].role = role;
        snap.nodes[3].table_info = table_info;
        snap
    };
    with_part(Role::Cell, Some(info(Some(2), Some(1))))
        .validate()
        .expect("a cell with both coordinates is valid");
    with_part(Role::Row, None)
        .validate()
        .expect("a list row needs no table metadata");
    for (role, table_info) in [
        (Role::Table, None),
        (Role::Cell, None),
        (Role::ColumnHeader, None),
        (Role::RowHeader, None),
        (Role::Cell, Some(info(None, None))),
        (Role::Cell, Some(info(Some(2), None))),
        (Role::Row, Some(info(None, None))),
        (Role::RowHeader, Some(info(None, Some(0)))),
        (Role::ColumnHeader, Some(info(Some(0), None))),
        (
            Role::Table,
            Some(TableInfo {
                row_span: 0,
                ..info(None, None)
            }),
        ),
    ] {
        assert!(with_part(role, table_info).validate().is_err(), "{role:?}");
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
    assert!(app.set_focus(Some(id)));
    let snap = app.a11y_snapshot();
    assert!(snap.node(id).unwrap().children.is_empty());
    assert_eq!(snap.active_descendant, None);
    assert_eq!(snap.node(id).unwrap().relations.active_descendant, None);
    snap.validate()
        .expect("App publishes a tree its own validator accepts");
}
