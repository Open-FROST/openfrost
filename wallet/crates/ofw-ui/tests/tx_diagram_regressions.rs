#![forbid(unsafe_code)]

use std::any::Any;

use ofw_ui::{
    compute_fee, A11yAction, A11yKey, A11yResult, A11yValue, App, Event, Key, Mods, NodeId,
    NodeIdMap, Point, Role, Size, States, Theme, TxDiagram, TxFee, TxInput, TxModel, TxOutput,
    MAX_A11Y_DETAIL_NODES, MAX_BTC_SATS,
};

fn mk_in(vout: u32, val: Option<u64>, label: Option<&str>, sighash: Option<&str>) -> TxInput {
    TxInput {
        outpoint: format!("deadbeef:{vout}"),
        value_sats: val,
        address_or_script: format!("tb1pinput{vout}"),
        label: label.map(str::to_string),
        sequence: 0xFFFF_FFFD,
        sighash_type: sighash.map(str::to_string),
    }
}

fn mk_out(index: usize, value_sats: u64, script_hex: String, change: bool) -> TxOutput {
    TxOutput {
        index,
        value_sats,
        address: Some(format!(
            "tb1p0123456789abcdef0123456789abcdef0123456789out{index}"
        )),
        script_hex,
        is_inferred_change: change,
        label: Some("Cold".into()),
    }
}

fn many_inputs_model(warnings: Vec<String>) -> TxModel {
    let inputs: Vec<TxInput> = (0..127)
        .map(|i| mk_in(i, Some(10_000), None, None))
        .collect();
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(800),
        inputs,
        outputs: vec![mk_out(0, 100_000, "5120aa".into(), false)],
        warnings,
    }
}

fn long_script_model(script: &str) -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(401),
        inputs: vec![mk_in(
            0,
            Some(MAX_BTC_SATS),
            Some("Vault"),
            Some("ALL|ANYONECANPAY"),
        )],
        outputs: vec![
            mk_out(0, MAX_BTC_SATS - 2_000, script.into(), false),
            mk_out(1, 0, "6a".into(), true),
        ],
        warnings: Vec::new(),
    }
}

fn find_id(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}

#[test]
fn compute_fee_is_order_independent_for_unknown_and_invalid_inputs() {
    let a = [
        mk_in(0, None, None, None),
        mk_in(1, Some(u64::MAX), None, None),
    ];
    let b = [
        mk_in(1, Some(u64::MAX), None, None),
        mk_in(0, None, None, None),
    ];
    assert_eq!(compute_fee(&a, &[]), compute_fee(&b, &[]));
    assert!(matches!(compute_fee(&a, &[]), TxFee::Invalid(_)));
}

#[test]
fn detail_budget_preserves_outputs_and_warnings_and_paginates_omitted_inputs() {
    let model = many_inputs_model(vec!["High fee warning".into()]);
    let mut app = App::new(Box::new(TxDiagram::new(model)), Theme::light());
    app.resize(Size::new(760.0, 260.0), 1.0);
    // 127 inputs at 31 a page take five pages. The output and the warning fit, so every page
    // shows them.
    for page in 0..5 {
        let snap = app.a11y_snapshot();
        assert!(snap.nodes.iter().any(|n| n.name == "Transaction warning"));
        assert!(snap.nodes.iter().any(|n| n.name == "Output 1"));
        let details = snap.node(find_id(&app, "Linear details")).unwrap();
        assert!(details.children.len() <= MAX_A11Y_DETAIL_NODES);
        let last = snap.nodes.iter().any(|n| n.name == "Input 127");
        assert_eq!(last, page == 4, "page {page}");
        let more = find_id(&app, "Additional entries");
        let res = app.perform_a11y(more, A11yAction::Press, None).0;
        assert_eq!(res, A11yResult::Handled);
    }
}

fn scroll_of(app: &App) -> f32 {
    (app.root() as &dyn Any)
        .downcast_ref::<TxDiagram>()
        .unwrap()
        .scroll_offset()
}

#[test]
fn large_diagram_scrolls_outputs_into_view_via_a11y_wheel_and_keys() {
    let mut ids = NodeIdMap::new();
    let did = ids.id_for_key(A11yKey::widget("big-tx"));
    let diag = TxDiagram::new(many_inputs_model(Vec::new())).with_id(did);
    let mut app = App::with_id_map(Box::new(diag), Theme::light(), ids);
    app.resize(Size::new(760.0, 260.0), 1.0);
    let out_id = find_id(&app, "Outputs");
    assert!(app.a11y_snapshot().node(out_id).unwrap().bounds.bottom() > 260.0);
    assert_eq!(
        app.perform_a11y(out_id, A11yAction::ScrollTo, None).0,
        A11yResult::Handled
    );
    assert!(app.a11y_snapshot().node(out_id).unwrap().bounds.bottom() <= 260.0);
    let _ = app.set_focus(Some(did));
    app.handle(Event::Key {
        key: Key::Home,
        mods: Mods::NONE,
        down: true,
    });
    assert!(app.a11y_snapshot().node(out_id).unwrap().bounds.bottom() > 260.0);
    app.handle(Event::Scroll {
        at: Point::new(40.0, 40.0),
        dx: 0.0,
        dy: 400.0,
    });
    assert!(scroll_of(&app) > 0.0);
    let _ = app.render();
}

fn desc_of(app: &App, name: &str) -> String {
    let id = find_id(app, name);
    app.a11y_snapshot()
        .node(id)
        .unwrap()
        .description
        .clone()
        .unwrap_or_default()
}

#[test]
fn complete_600_char_script_sighash_linear_amount_reflow_and_durable_ids_hold() {
    let long_script = "ab".repeat(300);
    let model = long_script_model(&long_script);
    let mut ids = NodeIdMap::new();
    let did = ids.id_for_key(A11yKey::widget("diag-reflow"));
    let mut app = App::with_id_map(
        Box::new(TxDiagram::new(model.clone()).with_id(did)),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(520.0, 400.0), 1.0);
    assert!(desc_of(&app, "Input 1").contains("sighash ALL|ANYONECANPAY"));
    assert!(desc_of(&app, "Output 1").contains(&long_script));
    let snap = app.a11y_snapshot();
    assert!(
        snap.node(find_id(&app, "Outputs")).unwrap().bounds.y
            > snap.node(find_id(&app, "Inputs")).unwrap().bounds.y
    );
    let out2_before = find_id(&app, "Output 2");
    let _ = app.update_root(|r, _| {
        let d = (r as &mut dyn Any).downcast_mut::<TxDiagram>().unwrap();
        let mut swapped = model.clone();
        swapped.outputs.swap(0, 1);
        d.set_model(swapped);
    });
    assert_eq!(out2_before, find_id(&app, "Output 2"));
}

/// `GAP_ROWS` is the part of the 10-point gap below the inputs that only the background fills.
const GAP_ROWS: f32 = 8.0;

#[test]
fn an_empty_input_side_measures_the_text_it_paints() {
    // At 253 points and 200% text, "Amount unknown" wraps to two lines and "0.00000000 BTC" fits
    // one, so a box measured by the second text is too short for the first.
    let model = TxModel {
        inputs: Vec::new(),
        ..long_script_model("5120aa")
    };
    let theme = Theme::light().with_text_scale(2.0);
    let mut app = App::new(Box::new(TxDiagram::new(model)), theme);
    app.resize(Size::new(253.0, 900.0), 1.0);
    let snap = app.a11y_snapshot();
    let inputs = snap
        .nodes
        .iter()
        .find(|n| n.name == "Inputs")
        .unwrap()
        .bounds;
    let canvas = app.render();
    let (x0, x1) = (inputs.x.ceil() as u32, inputs.right().floor() as u32);
    let y0 = inputs.bottom().ceil() as u32;
    let bg = canvas.pixel(x0, y0);
    let ink = (y0..y0 + GAP_ROWS as u32).any(|y| (x0..x1).any(|x| canvas.pixel(x, y) != bg));
    assert!(!ink, "the empty input box painted text below its bounds");
}

/// `assert_identifier` checks that the detail entry `entry` holds a read-only text node `name`
/// whose `TextInfo` carries `full`, so a reader can move through it by character and word.
fn assert_identifier(app: &App, entry: &str, name: &str, full: &str) {
    let snap = app.a11y_snapshot();
    let parent = snap.node(find_id(app, entry)).unwrap();
    assert!(
        matches!(parent.value, Some(A11yValue::Int { value: Some(_), .. })),
        "{entry} keeps its amount as its value"
    );
    let node = parent
        .children
        .iter()
        .filter_map(|id| snap.node(*id))
        .find(|n| n.name == name)
        .unwrap_or_else(|| panic!("{entry} has no {name} node"));
    let text = node
        .text
        .as_ref()
        .unwrap_or_else(|| panic!("{entry} {name} has no TextInfo"));
    assert_eq!(text.value, full, "{entry} {name}");
    assert_eq!(node.role, Role::Text);
    assert!(
        node.states.contains(States::READ_ONLY),
        "{entry} {name} is read-only"
    );
}

#[test]
fn detail_identifiers_are_read_only_text_a_reader_can_move_through() {
    let long_script = "ab".repeat(300);
    let model = long_script_model(&long_script);
    let address = model.outputs[0].address.clone().unwrap();
    let mut app = App::new(Box::new(TxDiagram::new(model)), Theme::light());
    app.resize(Size::new(520.0, 400.0), 1.0);
    if let Err(err) = app.a11y_snapshot().validate() {
        panic!("{err:?}");
    }
    assert_identifier(&app, "Input 1", "Outpoint", "deadbeef:0");
    assert_identifier(&app, "Input 1", "Address or script", "tb1pinput0");
    assert_identifier(&app, "Output 1", "Address", &address);
    assert_identifier(&app, "Output 1", "Script", &long_script);
}
