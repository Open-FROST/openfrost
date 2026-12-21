#![forbid(unsafe_code)]

use ofw_ui::{
    compute_fee, A11yKey, A11yValue, App, NodeIdMap, Role, Size, Theme, TxDiagram, TxFee, TxInput,
    TxModel, TxOutput, MAX_A11Y_DETAIL_NODES, MAX_BTC_SATS, MAX_VISUAL_FLOW_NODES,
};

fn sample_input(vout: u32, value_sats: Option<u64>, label: Option<&str>) -> TxInput {
    TxInput {
        outpoint: format!("abcd0000:{vout}"),
        value_sats,
        address_or_script: format!("tb1pinput{vout}"),
        label: label.map(str::to_string),
        sequence: 0xFFFF_FFFD,
        sighash_type: Some("ALL".into()),
    }
}

fn sample_output(index: usize, value_sats: u64, change: bool, label: Option<&str>) -> TxOutput {
    TxOutput {
        index,
        value_sats,
        address: Some(format!("tb1poutput{index}")),
        script_hex: format!("5120{:064x}", index + 1),
        is_inferred_change: change,
        label: label.map(str::to_string),
    }
}

fn sample_model() -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(560),
        inputs: vec![
            sample_input(0, Some(100_000), Some("Vault\u{202E}Coin")),
            sample_input(1, Some(50_000), None),
        ],
        outputs: vec![
            sample_output(0, 120_000, false, Some("Supplier")),
            sample_output(1, 28_600, true, None),
        ],
        warnings: Vec::new(),
    }
}

#[test]
fn compute_fee_enforces_exact_u64_math_unknown_prevout_and_supply_cap() {
    let m = sample_model();
    assert_eq!(compute_fee(&m.inputs, &m.outputs), TxFee::Known(1_400));
    assert_eq!(compute_fee(&[], &m.outputs), TxFee::Unknown);
    let missing = [
        sample_input(0, Some(100_000), None),
        sample_input(1, None, None),
    ];
    assert_eq!(compute_fee(&missing, &m.outputs), TxFee::Unknown);
    let low_in = [sample_input(0, Some(50_000), None)];
    let hi_out = [sample_output(0, 60_000, false, None)];
    assert!(matches!(compute_fee(&low_in, &hi_out), TxFee::Invalid(_)));
    let over_in = [
        sample_input(0, Some(MAX_BTC_SATS), None),
        sample_input(1, Some(1), None),
    ];
    assert!(matches!(compute_fee(&over_in, &[]), TxFee::Invalid(_)));
    let over_out = [sample_output(0, MAX_BTC_SATS + 1, false, None)];
    assert!(matches!(
        compute_fee(&[sample_input(0, Some(100), None)], &over_out),
        TxFee::Invalid(_)
    ));
}

#[test]
fn tx_diagram_links_flows_to_and_details_relations() {
    let mut ids = NodeIdMap::new();
    let did = ids.id_for_key(A11yKey::widget("tx-diag"));
    let diagram = TxDiagram::new(sample_model()).with_id(did);
    assert_eq!(diagram.fee(), TxFee::Known(1_400));
    let mut app = App::with_id_map(Box::new(diagram), Theme::light(), ids);
    app.resize(Size::new(760.0, 260.0), 1.0);
    assert!(!app.is_locked());
    let snap = app.a11y_snapshot();
    snap.validate().expect("flow diagram validates");
    let root = snap.node(did).expect("diagram root");
    assert_eq!(root.role, Role::Group);
    let details_id = *root.relations.details.first().expect("details relation");
    assert_eq!(snap.node(details_id).unwrap().name, "Linear details");
    let inputs = snap.nodes.iter().find(|n| n.name == "Inputs").unwrap();
    let tx = snap.nodes.iter().find(|n| n.name == "Transaction").unwrap();
    let outputs = snap.nodes.iter().find(|n| n.name == "Outputs").unwrap();
    assert_eq!(inputs.relations.flows_to, vec![tx.id]);
    assert_eq!(tx.relations.flows_to, vec![outputs.id]);
}

#[test]
fn tx_diagram_exposes_exact_fee_inferred_change_and_sanitized_labels() {
    let mut app = App::new(Box::new(TxDiagram::new(sample_model())), Theme::light());
    app.resize(Size::new(760.0, 260.0), 1.0);
    let snap = app.a11y_snapshot();
    let fee = snap
        .nodes
        .iter()
        .find(|n| n.name == "Transaction fee")
        .unwrap();
    assert_eq!(
        fee.value,
        Some(A11yValue::int(1_400, "0.00001400 BTC (1,400 sats)"))
    );
    assert_eq!(fee.description.as_deref(), Some("10.0 sat/vB"));
    let out2 = snap.nodes.iter().find(|n| n.name == "Output 2").unwrap();
    assert!(out2
        .description
        .as_deref()
        .unwrap_or("")
        .contains("OpenFROST Wallet believes output 2 is change"));
    let in1 = snap.nodes.iter().find(|n| n.name == "Input 1").unwrap();
    assert!(in1
        .description
        .as_deref()
        .unwrap_or("")
        .contains("Wallet label, Vault[U+202E RLO]Coin"));
}

#[test]
fn tx_diagram_reflows_linearly_at_200_percent_and_reports_unknown_fee() {
    let mut model = sample_model();
    model.inputs[1].value_sats = None;
    let diagram = TxDiagram::new(model);
    let mut app = App::new(Box::new(diagram), Theme::light().with_text_scale(2.0));
    app.resize(Size::new(460.0, 340.0), 2.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("linear unknown diagram validates");
    let inputs = snap.nodes.iter().find(|n| n.name == "Inputs").unwrap();
    let tx = snap.nodes.iter().find(|n| n.name == "Transaction").unwrap();
    let outputs = snap.nodes.iter().find(|n| n.name == "Outputs").unwrap();
    assert!(tx.bounds.y > inputs.bounds.y);
    assert!(outputs.bounds.y > tx.bounds.y);
    let fee = snap
        .nodes
        .iter()
        .find(|n| n.name == "Transaction fee")
        .unwrap();
    assert_eq!(fee.value, Some(A11yValue::unknown_int()));
    assert!(!fee.description.as_deref().unwrap_or("").contains("sat/vB"));
    let _ = app.render();
}

#[test]
fn tx_diagram_bounds_hostile_ten_thousand_output_psbt_and_empty_viewport() {
    let outputs = (0..10_000)
        .map(|i| sample_output(i, 1_000, false, None))
        .collect();
    let model = TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: false,
        weight_wu: Some(1_000_000),
        inputs: vec![sample_input(0, Some(20_000_000), None)],
        outputs,
        warnings: vec!["Large payout batch".into()],
    };
    let mut app = App::new(Box::new(TxDiagram::new(model)), Theme::light());
    app.resize(Size::new(760.0, 900.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("large psbt validates");
    let details = snap.nodes.iter().find(|n| n.name == "Linear details");
    // The first page holds the fee, the warning, the input, 31 outputs and the pager.
    let shown = details.unwrap().children.len();
    assert!(shown == 3 + MAX_VISUAL_FLOW_NODES && shown <= MAX_A11Y_DETAIL_NODES);
    let _ = app.render();
    app.resize(Size::new(0.0, 0.0), 1.0);
    let _ = app.render();
    app.a11y_snapshot()
        .validate()
        .expect("zero viewport validates");
}

#[test]
fn transaction_name_warnings_sighash_and_wallet_labels_escape_tokens() {
    let raw = "[LF]\u{200B}";
    let escaped = "[U+005B]LF][U+200B ZWSP]";
    let mut model = sample_model();
    model.inputs[0].sighash_type = Some(raw.into());
    model.inputs[0].label = Some(raw.into());
    model.outputs[0].label = Some(raw.into());
    model.warnings.push(raw.into());
    let mut app = App::new(
        Box::new(TxDiagram::new(model).with_name(raw)),
        Theme::light(),
    );
    app.resize(Size::new(760.0, 360.0), 1.0);
    let snap = app.a11y_snapshot();
    let node = |name: &str| snap.nodes.iter().find(|n| n.name == name).unwrap();
    assert_eq!(node(escaped).role, Role::Group);
    let input = node("Input 1").description.as_deref().unwrap();
    assert!(input.ends_with(&format!("sighash {escaped}. Wallet label, {escaped}")));
    assert_eq!(
        node("Output 1").description.as_deref(),
        Some(format!("Wallet label, {escaped}").as_str())
    );
    assert!(matches!(&node("Transaction warning").value,
        Some(A11yValue::Text(text)) if text.as_str() == escaped));
}

#[test]
fn over_cap_amounts_are_invalid_in_both_directions_but_missing_stays_unknown() {
    let mut model = sample_model();
    model.inputs[0].value_sats = Some(MAX_BTC_SATS + 1);
    model.inputs[1].value_sats = None;
    model.outputs[0].value_sats = u64::MAX;
    let mut app = App::new(Box::new(TxDiagram::new(model)), Theme::light());
    app.resize(Size::new(760.0, 360.0), 1.0);
    let snap = app.a11y_snapshot();
    let amounts: Vec<_> = snap
        .nodes
        .iter()
        .filter(|n| n.name == "Amount")
        .map(|n| n.value.as_ref().unwrap())
        .collect();
    let invalid = A11yValue::Int {
        value: None,
        text: "Amount invalid".into(),
    };
    assert_eq!(amounts[0], &invalid);
    assert_eq!(amounts[1], &A11yValue::unknown_int());
    assert_eq!(amounts[2], &invalid);
}

#[test]
fn invalid_fee_explains_the_failure_on_both_nodes() {
    for (input, output, reason) in [
        (MAX_BTC_SATS + 1, 0, "Input sum exceeds 21,000,000 BTC"),
        (1, MAX_BTC_SATS + 1, "Output sum exceeds 21,000,000 BTC"),
        (1, 2, "Outputs exceed inputs"),
    ] {
        let mut model = sample_model();
        model.inputs = vec![sample_input(0, Some(input), None)];
        model.outputs = vec![sample_output(0, output, false, None)];
        let mut app = App::new(Box::new(TxDiagram::new(model)), Theme::light());
        app.resize(Size::new(760.0, 360.0), 1.0);
        let snap = app.a11y_snapshot();
        let fees: Vec<_> = snap
            .nodes
            .iter()
            .filter(|n| n.name == "Transaction fee")
            .map(|n| n.value.clone())
            .collect();
        let invalid = A11yValue::Int {
            value: None,
            text: format!("Fee invalid. {reason}").into(),
        };
        assert_eq!(fees, vec![Some(invalid); 2]);
    }
}

#[test]
fn missing_to_invalid_changes_both_fee_values() {
    let mut model = sample_model();
    model.inputs = vec![sample_input(0, None, None)];
    let mut app = App::new(Box::new(TxDiagram::new(model.clone())), Theme::light());
    app.resize(Size::new(760.0, 360.0), 1.0);
    let before = app.a11y_snapshot();
    model.inputs[0].value_sats = Some(MAX_BTC_SATS + 1);
    let _ = app.update_root(|r, _| {
        let tx = (r as &mut dyn std::any::Any)
            .downcast_mut::<TxDiagram>()
            .unwrap();
        tx.set_model(model);
    });
    let after = app.a11y_snapshot();
    for node in before.nodes.iter().filter(|n| n.name == "Transaction fee") {
        assert_eq!(node.value, Some(A11yValue::unknown_int()));
        assert!(after
            .events
            .contains(&ofw_ui::A11yEvent::ValueChanged(node.id)));
    }
}
