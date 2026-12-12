//! This module builds the semantic accessibility tree for [`super::TxDiagram`], linking
//! `flows_to` groups and a bounded `Linear details` group.

use super::layout::DiagramLayout;
use super::model::{
    compute_fee, input_detail_desc, output_detail_desc, safe_or, tx_meta_line, TxFee, TxInput,
    TxModel, TxOutput, MAX_A11Y_DETAIL_NODES,
};
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role};
use crate::geometry::Rect;
use crate::widgets::sats::{format_fee_rate_tenths, sats_a11y_value};

pub(super) fn build_diagram_a11y(
    widget_id: NodeId,
    name: &str,
    model: &TxModel,
    layout: &DiagramLayout,
    builder: &mut A11yBuilder,
) -> Option<NodeId> {
    let root = A11yNode::new(widget_id, Role::Group, name, builder.bounds(layout.size));
    let mut ids = GroupIds::default();
    let root_id = builder.with_node(root, |b| {
        let in_l = [
            "ofw-ui:tx-inputs",
            "Inputs",
            "Input count",
            "input",
            "inputs",
        ];
        let out_l = [
            "ofw-ui:tx-outputs",
            "Outputs",
            "Output count",
            "output",
            "outputs",
        ];
        ids.inputs = emit_count_group(widget_id, in_l, model.inputs.len(), layout.inputs_group, b);
        ids.tx = emit_tx_group(widget_id, model, layout, b);
        ids.outputs = emit_count_group(
            widget_id,
            out_l,
            model.outputs.len(),
            layout.outputs_group,
            b,
        );
        ids.details = emit_details_group(widget_id, model, layout, b);
    });
    wire_relations(builder, root_id, ids);
    Some(root_id)
}

#[derive(Default, Clone, Copy)]
struct GroupIds {
    inputs: Option<NodeId>,
    tx: Option<NodeId>,
    outputs: Option<NodeId>,
    details: Option<NodeId>,
}

fn wire_relations(builder: &mut A11yBuilder, root_id: NodeId, ids: GroupIds) {
    if let (Some(in_id), Some(tx_id)) = (ids.inputs, ids.tx) {
        if let Some(node) = builder.node_mut(in_id) {
            node.relations.flows_to = vec![tx_id];
        }
    }
    if let (Some(tx_id), Some(out_id)) = (ids.tx, ids.outputs) {
        if let Some(node) = builder.node_mut(tx_id) {
            node.relations.flows_to = vec![out_id];
        }
    }
    if let Some(det_id) = ids.details {
        if let Some(node) = builder.node_mut(root_id) {
            node.relations.details = vec![det_id];
        }
    }
}

fn emit_count_group(
    wid: NodeId,
    labels: [&str; 5],
    count: usize,
    local_bounds: Rect,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let [key_kind, group_name, leaf_name, singular, plural] = labels;
    let gid = b.id_for_key(A11yKey::model(key_kind, wid.raw()));
    let bounds = local_bounds.translate(b.origin());
    let group = A11yNode::new(gid, Role::Group, group_name, bounds);
    let live = b.with_node(group, |b| {
        let tid = b.id_for_key(A11yKey::model(key_kind, wid.raw()).part("count"));
        let mut leaf = A11yNode::new(tid, Role::Text, leaf_name, bounds);
        let word = if count == 1 { singular } else { plural };
        leaf.value = Some(A11yValue::int(
            count.min(i64::MAX as usize) as i64,
            format!("{count} {word}"),
        ));
        b.add_leaf(leaf);
    });
    Some(live)
}

fn emit_tx_group(
    wid: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-summary", wid.raw()));
    let bounds = layout.tx_group.translate(b.origin());
    let group = A11yNode::new(gid, Role::Group, "Transaction", bounds);
    let live = b.with_node(group, |b| {
        emit_fee_leaf(wid, model, bounds, b);
        let mid = b.id_for_key(A11yKey::model("ofw-ui:tx-meta", wid.raw()));
        let mut meta = A11yNode::new(mid, Role::Text, "Transaction metadata", bounds);
        meta.value = Some(A11yValue::Text(tx_meta_line(model)));
        b.add_leaf(meta);
    });
    Some(live)
}

fn emit_fee_leaf(wid: NodeId, model: &TxModel, bounds: Rect, b: &mut A11yBuilder) {
    let fid = b.id_for_key(A11yKey::model("ofw-ui:tx-fee", wid.raw()));
    let mut leaf = A11yNode::new(fid, Role::Text, "Transaction fee", bounds);
    match compute_fee(&model.inputs, &model.outputs) {
        TxFee::Known(sats) => {
            leaf.value = Some(sats_a11y_value(Some(sats)));
            leaf.description = model
                .weight_wu
                .and_then(|w| format_fee_rate_tenths(sats, w));
        }
        TxFee::Unknown => {
            leaf.value = Some(A11yValue::unknown_int());
            leaf.description = Some("Fee unknown.".to_string());
        }
        TxFee::Invalid(reason) => {
            leaf.value = Some(A11yValue::unknown_int());
            leaf.description = Some(format!("Fee invalid. {reason}"));
        }
    }
    b.add_leaf(leaf);
}

fn emit_details_group(
    wid: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-details", wid.raw()));
    let bounds = layout.details_group.translate(b.origin());
    let group = A11yNode::new(gid, Role::Group, "Linear details", bounds);
    let total = model
        .inputs
        .len()
        .saturating_add(model.outputs.len())
        .saturating_add(model.warnings.len());
    let cap = if total > MAX_A11Y_DETAIL_NODES {
        MAX_A11Y_DETAIL_NODES - 1
    } else {
        total
    };
    let live = b.with_node(group, |b| {
        emit_bounded_details(wid, model, bounds, total, cap, b)
    });
    Some(live)
}

fn emit_bounded_details(
    wid: NodeId,
    model: &TxModel,
    bounds: Rect,
    total: usize,
    cap: usize,
    b: &mut A11yBuilder,
) {
    let mut emitted = 0_usize;
    for (i, inp) in model.inputs.iter().take(cap).enumerate() {
        emit_input_detail(wid, i, inp, bounds, b);
        emitted += 1;
    }
    for (i, out) in model.outputs.iter().take(cap - emitted).enumerate() {
        emit_output_detail(wid, i, out, bounds, b);
        emitted += 1;
    }
    for (i, warn) in model.warnings.iter().take(cap - emitted).enumerate() {
        emit_warning_detail(wid, i, warn, bounds, b);
        emitted += 1;
    }
    if total > emitted {
        let oid = b.id_for_key(A11yKey::model("ofw-ui:tx-detail-overflow", wid.raw()));
        let mut leaf = A11yNode::new(oid, Role::Text, "Additional entries", bounds);
        let msg = format!(
            "{} additional transaction entries omitted from details tree.",
            total - emitted
        );
        leaf.value = Some(A11yValue::Text(msg));
        b.add_leaf(leaf);
    }
}

fn emit_input_detail(wid: NodeId, idx: usize, inp: &TxInput, bounds: Rect, b: &mut A11yBuilder) {
    let key = A11yKey::model("ofw-ui:tx-detail-in", wid.raw()).part(format!("i-{idx}"));
    let mut node = A11yNode::new(
        b.id_for_key(key),
        Role::Text,
        format!("Input {}", idx + 1),
        bounds,
    );
    node.value = Some(sats_a11y_value(inp.value_sats));
    node.description = Some(input_detail_desc(inp));
    b.add_leaf(node);
}

fn emit_output_detail(wid: NodeId, idx: usize, out: &TxOutput, bounds: Rect, b: &mut A11yBuilder) {
    let key = A11yKey::model("ofw-ui:tx-detail-out", wid.raw()).part(format!("o-{idx}"));
    let num = out.index.saturating_add(1);
    let mut node = A11yNode::new(
        b.id_for_key(key),
        Role::Text,
        format!("Output {num}"),
        bounds,
    );
    node.value = Some(sats_a11y_value(Some(out.value_sats)));
    node.description = Some(output_detail_desc(out, num));
    b.add_leaf(node);
}

fn emit_warning_detail(wid: NodeId, idx: usize, warn: &str, bounds: Rect, b: &mut A11yBuilder) {
    let key = A11yKey::model("ofw-ui:tx-detail-warn", wid.raw()).part(format!("w-{idx}"));
    let mut node = A11yNode::new(b.id_for_key(key), Role::Text, "Transaction warning", bounds);
    node.value = Some(A11yValue::Text(safe_or(warn, "Warning")));
    b.add_leaf(node);
}
