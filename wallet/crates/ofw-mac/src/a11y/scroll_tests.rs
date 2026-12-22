use super::*;
use crate::a11y::A11yBridge;
use ofw_ui::{widgets::dialog::ScrollPane, App, Column, Size, Theme, TxDiagram, TxModel, TxOutput};
fn review() -> App {
    let model = TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: false,
        weight_wu: None,
        inputs: vec![],
        warnings: vec![],
        outputs: (0..6)
            .map(|index| TxOutput {
                index,
                value_sats: 10,
                address: None,
                script_hex: "51".into(),
                is_inferred_change: false,
                label: None,
            })
            .collect(),
    };
    let page = Column::new().push(TxDiagram::new(model));
    let pane = ScrollPane::intrinsic(page)
        .reveal_groups()
        .overlapping_pages();
    let mut app = App::new(Box::new(pane), Theme::light().with_text_scale(2.));
    app.resize(Size::new(700., 300.), 1.);
    app
}

fn scroll_token(bridge: &mut A11yBridge, node: &A11yNode) -> u64 {
    register_node_actions(bridge, node)
        .iter()
        .find(|item| item.0 == "Scroll to visible")
        .expect("native scroll action")
        .1
}
#[test]
fn native_custom_action_reveals_an_offscreen_output() {
    let mut app = review();
    let mut bridge = A11yBridge::new();
    let _ = bridge.prepare_sync(1, &mut app);
    let snap = app.a11y_snapshot();
    let n = snap
        .nodes
        .iter()
        .find(|n| n.name == "Output 6" && n.role == Role::Group)
        .unwrap();
    assert!(n.actions.scroll_to && n.bounds.y > n.clip.unwrap().bottom());
    let tree = EffectiveTree::build(&snap);
    assert!(node_offers_custom_actions(&snap, &tree, n));
    let token = scroll_token(&mut bridge, n);
    let (id, action) = resolve_custom_action(&bridge, &snap, n, token).unwrap();
    assert_eq!(action, A11yAction::ScrollTo);
    assert_eq!(app.perform_a11y(id, action, None).0, A11yResult::Handled);
    let after = app.a11y_snapshot();
    let shown = after.nodes.iter().find(|n| n.id == id).unwrap();
    assert!(shown.bounds.bottom() <= shown.clip.unwrap().bottom());
    let mut stale = n.clone();
    stale.actions.scroll_to = false;
    assert!(resolve_custom_action(&bridge, &snap, &stale, token).is_none());
}
