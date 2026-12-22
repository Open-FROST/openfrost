use super::valid_pair_snapshot;
use ofw_ui::{
    A11yEvent, A11yNode, A11yValue, Announcement, CustomAction, LiveRegion, LiveRelevant, NodeId,
    Politeness, Rect, Relations, SetInfo, SortDirection, TableInfo, TextAttributeRun, TextInfo,
};

fn set_metadata(node: &mut A11yNode, root_id: NodeId) {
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
}

fn set_table(node: &mut A11yNode) {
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
}

fn set_text(node: &mut A11yNode) {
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
}

#[test]
fn canonical_json_serializes_all_optional_metadata_and_escapes_strings() {
    let (mut snap, root_id, child_id) = valid_pair_snapshot();
    let node = &mut snap.nodes[1];
    set_metadata(node, root_id);
    set_table(node);
    set_text(node);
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
