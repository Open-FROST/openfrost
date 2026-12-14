//! This module emits the `Linear details` of [`super::TxDiagram`]: the fee, then the warnings,
//! inputs and outputs the current page paints, each at its painted rect, and a node at each pager
//! that turns the same page the pointer pagers turn.

use std::collections::BTreeMap;

use super::a11y::{DiagramTarget, TargetMap};
use super::layout::DiagramLayout;
use super::model::{
    fee_a11y_parts, input_detail_desc, output_detail_desc, safe_or, safe_script_or, TxInput,
    TxModel, TxOutput,
};
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role, States, TextInfo};
use crate::geometry::Rect;
use crate::widgets::sats::sats_a11y_value;

pub(super) fn emit_details_group(
    wid: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-details", wid.raw()));
    let bounds = layout.details_group.translate(b.origin());
    let group = A11yNode::new(gid, Role::Group, "Linear details", bounds);
    let live = b.with_node(group, |b| {
        let mut seen = BTreeMap::new();
        emit_fee_detail(wid, model, layout.card.fee.translate(b.origin()), b);
        let warns = &model.warnings[layout.spec.warnings.range()];
        for (warn, block) in warns.iter().zip(&layout.card.warnings) {
            let bounds = block.rect.translate(b.origin());
            emit_warning_detail(wid, warn, bounds, &mut seen, b);
        }
        emit_io_details(wid, model, layout, &mut seen, b);
        emit_pager_details(wid, layout, targets, b);
    });
    Some(live)
}

fn emit_io_details(
    wid: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let (ins, outs) = (layout.spec.inputs, layout.spec.outputs);
    let inputs = model.inputs[ins.range()].iter().zip(&layout.input_rects);
    for (offset, (inp, rect)) in inputs.enumerate() {
        let bounds = rect.translate(b.origin());
        emit_input_detail(wid, ins.start + offset, inp, bounds, seen, b);
    }
    let outputs = model.outputs[outs.range()].iter().zip(&layout.output_rects);
    for (out, rect) in outputs {
        emit_output_detail(wid, out, rect.translate(b.origin()), seen, b);
    }
}

/// `PAGER_KEYS` keys the press node of each pager by its purpose, in `pager_slots` order, so a
/// pager keeps its node while other pagers come and go.
const PAGER_KEYS: [&str; 3] = [
    "ofw-ui:tx-detail-overflow-inputs",
    "ofw-ui:tx-detail-overflow-outputs",
    "ofw-ui:tx-detail-overflow-warnings",
];

/// `emit_pager_details` publishes a press that turns the page at each pager the page paints. Each
/// names the page the details show.
fn emit_pager_details(
    wid: NodeId,
    layout: &DiagramLayout,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) {
    let spec = layout.spec;
    let msg = format!(
        "Page {} of {}. {} transaction entries on other pages. Activate for next page.",
        spec.page + 1,
        spec.pages,
        spec.others()
    );
    let slots = PAGER_KEYS.iter().zip(layout.pager_slots());
    for (key, rect) in slots.filter_map(|(key, rect)| Some((key, rect?))) {
        let oid = b.id_for_key(A11yKey::model(*key, wid.raw()));
        let bounds = rect.translate(b.origin());
        let mut leaf = A11yNode::new(oid, Role::Button, "Additional entries", bounds);
        leaf.actions.press = true;
        leaf.value = Some(A11yValue::Text(msg.clone()));
        let live = b.add_leaf(leaf);
        let mut map = targets.borrow_mut();
        map.insert(oid, DiagramTarget::NextPage);
        map.insert(live, DiagramTarget::NextPage);
    }
}

fn emit_fee_detail(wid: NodeId, model: &TxModel, bounds: Rect, b: &mut A11yBuilder) {
    let fid = b.id_for_key(A11yKey::model("ofw-ui:tx-detail-fee", wid.raw()));
    let mut leaf = A11yNode::new(fid, Role::Text, "Transaction fee", bounds);
    let (val, desc) = fee_a11y_parts(model);
    (leaf.value, leaf.description) = (Some(val), desc);
    b.add_leaf(leaf);
}

fn next_key(wid: NodeId, kind: &str, tag: String, seen: &mut BTreeMap<String, usize>) -> A11yKey {
    let n = seen.entry(tag.clone()).or_insert(0);
    let occ = *n;
    *n += 1;
    A11yKey::model(kind, wid.raw())
        .part(tag)
        .part(occ.to_string())
}

fn emit_input_detail(
    wid: NodeId,
    idx: usize,
    inp: &TxInput,
    bounds: Rect,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let tag = format!("in-{}", safe_or(&inp.outpoint, "unknown"));
    let key = next_key(wid, "ofw-ui:tx-detail-in", tag, seen);
    let mut node = A11yNode::new(
        b.id_for_key(key.clone()),
        Role::Text,
        format!("Input {}", idx + 1),
        bounds,
    );
    (node.value, node.description) = (
        Some(sats_a11y_value(inp.value_sats)),
        Some(input_detail_desc(inp)),
    );
    let ids = [
        ("Outpoint", safe_or(&inp.outpoint, "")),
        (
            "Address or script",
            safe_script_or(&inp.address_or_script, ""),
        ),
    ];
    b.with_node(node, |b| emit_identifiers(&key, ids, bounds, b));
}

fn emit_output_detail(
    wid: NodeId,
    out: &TxOutput,
    bounds: Rect,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let key = next_key(
        wid,
        "ofw-ui:tx-detail-out",
        format!("out-{}", out.index),
        seen,
    );
    let (num, addr) = (out.index.saturating_add(1), out.address.as_deref());
    let name = format!("Output {num}");
    let mut node = A11yNode::new(b.id_for_key(key.clone()), Role::Text, name, bounds);
    (node.value, node.description) = (
        Some(sats_a11y_value(Some(out.value_sats))),
        Some(output_detail_desc(out, num)),
    );
    let ids = [
        ("Address", safe_script_or(addr.unwrap_or(""), "")),
        ("Script", safe_script_or(&out.script_hex, "")),
    ];
    b.with_node(node, |b| emit_identifiers(&key, ids, bounds, b));
}

/// `emit_identifiers` publishes each identifier of a detail entry beneath it as a read-only text
/// node with `TextInfo`, so a screen reader moves through an outpoint, address or script by
/// character and word. The entry keeps its amount as its value. A blank identifier gets no node.
fn emit_identifiers(key: &A11yKey, ids: [(&str, String); 2], bounds: Rect, b: &mut A11yBuilder) {
    for (name, text) in ids.into_iter().filter(|(_, text)| !text.is_empty()) {
        let id = b.id_for_key(key.clone().part(name));
        let mut node = A11yNode::new(id, Role::Text, name, bounds);
        node.states.insert(States::READ_ONLY);
        node.value = Some(A11yValue::Text(text.clone()));
        node.text = Some(TextInfo {
            value: text,
            ..TextInfo::default()
        });
        b.add_leaf(node);
    }
}

fn emit_warning_detail(
    wid: NodeId,
    warn: &str,
    bounds: Rect,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let text = safe_or(warn, "Warning");
    let key = next_key(wid, "ofw-ui:tx-detail-warn", format!("warn-{text}"), seen);
    let mut node = A11yNode::new(b.id_for_key(key), Role::Text, "Transaction warning", bounds);
    node.value = Some(A11yValue::Text(text));
    b.add_leaf(node);
}
