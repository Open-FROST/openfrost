mod common;

use common::CompositeList;
use ofw_ui::{
    sanitize_live_arg, A11yEvent, A11yKey, A11yNode, A11ySnapshot, A11yValue, Announcement, App,
    CustomAction, Event, Key, LiveRegion, LiveRelevant, Mods, NodeId, NodeIdMap, Politeness,
    Priority, Rect, Relations, Role, SetInfo, Size, SortDirection, States, TableInfo,
    TextAttributeRun, TextInfo, Theme,
};

fn valid_pair_snapshot() -> (A11ySnapshot, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let root_id = ids.id_for_key(A11yKey::widget("window"));
    let child_id = ids.id_for_key(A11yKey::widget("child"));
    let mut root = A11yNode::new(
        root_id,
        Role::Window,
        "Win",
        Rect::new(0.0, 0.0, 200.0, 100.0),
    );
    root.children.push(child_id);
    let mut child = A11yNode::new(
        child_id,
        Role::Button,
        "Go",
        Rect::new(0.0, 0.0, 80.0, 32.0),
    );
    child.parent = Some(root_id);
    let snap = A11ySnapshot {
        revision: 1,
        root: root_id,
        nodes: vec![root, child],
        focus: None,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    (snap, root_id, child_id)
}

#[test]
fn snapshot_validation_rejects_broken_links_and_cycles() {
    let (base, root_id, _) = valid_pair_snapshot();
    base.validate().expect("base snapshot is valid");

    let mut dup = base.clone();
    dup.nodes.push(dup.nodes[1].clone());
    assert!(dup.validate().is_err());

    let mut dangling = base.clone();
    dangling.nodes[1].relations.labelled_by.push(NodeId::next());
    assert!(dangling.validate().is_err());

    let mut bad_parent = base.clone();
    bad_parent.nodes[1].children.push(root_id);
    let err = bad_parent.validate().unwrap_err();
    assert!(err.message.contains("disagrees on parent"));

    let mut cycle = base;
    let (a, b) = (NodeId::next(), NodeId::next());
    let mut node_a = A11yNode::new(a, Role::Group, "A", Rect::new(0.0, 0.0, 10.0, 10.0));
    node_a.parent = Some(b);
    node_a.children.push(b);
    let mut node_b = A11yNode::new(b, Role::Group, "B", Rect::new(0.0, 0.0, 10.0, 10.0));
    node_b.parent = Some(a);
    node_b.children.push(a);
    cycle.nodes.push(node_a);
    cycle.nodes.push(node_b);
    let err = cycle.validate().unwrap_err();
    assert!(
        err.message.contains("cycle"),
        "expected cycle error, got: {}",
        err.message
    );
}

#[test]
fn snapshot_validation_rejects_bad_actions_focus_and_ranges() {
    let (base, _, child_id) = valid_pair_snapshot();

    let mut unnamed = base.clone();
    unnamed.nodes[1].actions.custom.push(CustomAction {
        id: "show_qr".into(),
        name: String::new(),
    });
    assert!(unnamed.validate().is_err());

    let mut dis_act = base.clone();
    dis_act.nodes[1].states = States::DISABLED;
    dis_act.nodes[1].actions.press = true;
    assert!(dis_act.validate().is_err());

    let mut hidden_focus = base.clone();
    hidden_focus.nodes[1].states = States::INACCESSIBLE | States::FOCUSED;
    hidden_focus.focus = Some(child_id);
    assert!(hidden_focus.validate().is_err());

    let mut bad_table = base.clone();
    bad_table.nodes[1].table_info = Some(TableInfo {
        rows: 2,
        cols: 2,
        row: Some(2),
        col: Some(0),
        row_span: 1,
        col_span: 1,
        sort: Some(SortDirection::Ascending),
    });
    assert!(bad_table.validate().is_err());

    let mut bad_set = base;
    bad_set.nodes[1].set_info = Some(SetInfo {
        position: 0,
        size: 3,
    });
    assert!(bad_set.validate().is_err());
}

#[test]
fn unicode_scalar_text_bounds() {
    let info = TextInfo {
        value: "₿é◊".to_string(),
        selection: (0, 2),
        caret: 2,
        marked_range: None,
        attributes: Vec::new(),
        char_bounds: vec![
            Rect::new(10.0, 20.0, 8.0, 14.0),
            Rect::new(18.0, 20.0, 7.0, 14.0),
            Rect::new(25.0, 20.0, 9.0, 14.0),
        ],
    };
    assert_eq!((info.scalar_len(), info.slice((0, 2))), (3, Some("₿é")));
    assert_eq!(
        info.range_bounds((0, 2)),
        Some(Rect::new(10.0, 20.0, 15.0, 14.0))
    );
    assert_eq!(
        info.range_bounds((3, 3)),
        Some(Rect::new(34.0, 20.0, 0.0, 14.0))
    );
    assert_eq!(info.range_bounds((2, 1)), None);
}

#[test]
fn exact_values_and_sanitized_announcements() {
    assert_eq!(
        A11yValue::int(150_000, "0.0015 BTC"),
        A11yValue::Int {
            value: Some(150_000),
            text: "0.0015 BTC".into()
        }
    );
    assert_eq!(
        A11yValue::unknown_int(),
        A11yValue::Int {
            value: None,
            text: "Unknown".into()
        }
    );
    assert_eq!(
        sanitize_live_arg("Office\u{202E}\nPi"),
        "Office[U+202E RLO][LF]Pi"
    );
    assert_eq!(
        Announcement::assertive("Wrong network").priority,
        Priority::Assertive
    );
    assert_eq!(Role::ALL.len(), 34);
}

#[test]
fn canonical_json_serializes_all_optional_metadata_and_escapes_strings() {
    let (mut snap, root_id, child_id) = valid_pair_snapshot();
    let node = &mut snap.nodes[1];
    node.description = Some("Quote \"a\"\\b\n\u{2028}".into());
    node.value = Some(A11yValue::Range {
        value: Some(2.0),
        min: 0.0,
        max: 3.0,
        step: 1.0,
        text: "2 of 3".into(),
    });
    node.actions.custom.push(CustomAction {
        id: "show_qr".into(),
        name: "Show QR".into(),
    });
    node.relations = Relations {
        headers: vec![root_id],
        ..Relations::default()
    };
    node.clip = Some(Rect::new(0.0, 0.0, 80.0, 32.0));
    node.set_info = Some(SetInfo {
        position: 1,
        size: 5,
    });
    node.table_info = Some(TableInfo {
        rows: 5,
        cols: 3,
        row: Some(0),
        col: Some(1),
        row_span: 1,
        col_span: 1,
        sort: Some(SortDirection::Descending),
    });
    node.live = Some(LiveRegion {
        politeness: Politeness::Polite,
        atomic: true,
        relevant: LiveRelevant::default(),
    });
    node.text = Some(TextInfo {
        value: "ab".into(),
        selection: (0, 2),
        caret: 2,
        marked_range: Some((0, 1)),
        attributes: vec![TextAttributeRun {
            start: 0,
            end: 1,
            bold: true,
            underline: true,
            invalid: false,
        }],
        char_bounds: vec![
            Rect::new(0.0, 0.0, 8.0, 14.0),
            Rect::new(8.0, 0.0, 8.0, 14.0),
        ],
    });
    snap.events
        .push(A11yEvent::Announcement(Announcement::polite("Ready")));
    snap.validate().expect("rich snapshot valid");
    let json = snap.to_json();
    assert!(json.contains("\"description\": \"Quote \\\"a\\\"\\\\b\\u000a\\u2028\""));
    assert!(json.contains("\"sort\": \"descending\""));
    assert!(json.contains("\"politeness\": \"polite\""));
    assert!(json.contains("\"kind\": \"announcement\""));
    assert_eq!(
        snap.node(child_id)
            .unwrap()
            .table_info
            .unwrap()
            .spoken_col(),
        Some(2)
    );
}

#[test]
fn persistent_node_ids_survive_reordering_and_delay_retirement() {
    let mut map = NodeIdMap::new();
    let (k1, k2) = (A11yKey::model("tx", 100), A11yKey::model("tx", 200));
    let (id1, id2) = (map.id_for_key(k1.clone()), map.id_for_key(k2.clone()));
    assert_ne!(id1, id2);
    assert_eq!((map.id_for_key(k2), map.id_for_key(k1.clone())), (id2, id1));
    assert!(map.retire(id1) && map.is_retired(id1) && map.pending_release() == vec![id1]);
    assert_ne!(map.id_for_key(A11yKey::model("tx", 300)), id1);
    assert!(map.release(id1) && !map.is_retired(id1) && map.pending_release().is_empty());
    assert_eq!(map.id_for_key(k1), id1);

    let mut map2 = NodeIdMap::new();
    let k_tmp = A11yKey::model("tx", 400);
    let tmp_id = map2.id_for_key(k_tmp.clone());
    assert!(map2.retire(tmp_id));
    assert_ne!(map2.id_for_key(k_tmp), tmp_id);
    assert!(map2.release(tmp_id));

    let mut ids = NodeIdMap::new();
    let list_id = ids.id_for_key(A11yKey::widget("list"));
    let list = CompositeList::new(list_id, "Rows", vec![(42, "First"), (99, "Second")]);
    let mut app = App::with_id_map(Box::new(list), Theme::light(), ids);
    app.resize(Size::new(200.0, 100.0), 1.0);
    app.handle(Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    });
    let before = app.a11y_snapshot().node(list_id).unwrap().children.clone();
    app.handle(Event::Key {
        key: Key::Char('r'),
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(
        app.a11y_snapshot().node(list_id).unwrap().children,
        vec![before[1], before[0]]
    );
    app.handle(Event::Key {
        key: Key::Char('d'),
        mods: Mods::NONE,
        down: true,
    });
    let destroyed: Vec<NodeId> = app
        .a11y_snapshot()
        .events
        .iter()
        .filter_map(|e| match e {
            A11yEvent::Destroyed(id) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(destroyed, vec![before[0]]);
    app.release_destroyed_a11y(&destroyed);
}
