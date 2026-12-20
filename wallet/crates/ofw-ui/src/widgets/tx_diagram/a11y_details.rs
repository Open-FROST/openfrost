//! This module emits the `Linear details` of [`super::TxDiagram`]: the fee, then the warnings,
//! inputs and outputs the current page paints, each at its painted rect, and a node at each pager
//! that turns the same page the pointer pagers turn.

use std::collections::BTreeMap;

use super::a11y::{DiagramTarget, TargetMap};
use super::a11y_identifiers::{emit_identifier, Identifier};
use super::layout::DiagramLayout;
use super::model::{
    fee_a11y_parts, identifier_text, input_detail_desc, output_detail_desc, safe_or, TxInput,
    TxModel, TxOutput, MAX_LABEL_CHARS, MAX_SCRIPT_CHARS,
};
use super::side_box::SideBox;
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role};
use crate::access_escape::a11y_label;
use crate::geometry::Rect;
use crate::widgets::sats::sats_a11y_value;

pub(super) fn emit_details_group(
    wid: NodeId,
    model: &TxModel,
    warning_ids: &[NodeId],
    layout: &DiagramLayout,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    // After set_model the details wait for a layout cut for the new model.
    let spec = layout.spec;
    let warns = spec.warnings.shown_of(&model.warnings)?;
    let ids = spec.warnings.shown_of(warning_ids)?;
    let sides = (
        spec.inputs.shown_of(&model.inputs)?,
        spec.outputs.shown_of(&model.outputs)?,
    );
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-details", wid.raw()));
    let bounds = layout.details_group.translate(b.origin());
    let group = A11yNode::new(gid, Role::Group, "Linear details", bounds);
    Some(b.with_node(group, |b| {
        let mut seen = BTreeMap::new();
        emit_fee_detail(wid, model, layout.card.fee.translate(b.origin()), b);
        for ((warn, &id), block) in warns.iter().zip(ids).zip(&layout.card.warnings) {
            let bounds = block.rect.translate(b.origin());
            emit_warning_detail(id, warn, bounds, b);
        }
        emit_io_details(wid, sides, layout, &mut seen, b);
        emit_pager_details(wid, layout, targets, b);
    }))
}

/// `emit_io_details` publishes the inputs and outputs the page shows, `sides`, at their boxes.
fn emit_io_details(
    wid: NodeId,
    (inputs, outputs): (&[TxInput], &[TxOutput]),
    layout: &DiagramLayout,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let first = layout.spec.inputs.start;
    for (offset, (inp, item)) in inputs.iter().zip(&layout.inputs).enumerate() {
        emit_input_detail(wid, first + offset, inp, item, seen, b);
    }
    for (out, item) in outputs.iter().zip(&layout.outputs) {
        emit_output_detail(wid, out, item, seen, b);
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
    item: &SideBox,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let tag = format!("in-{}", safe_or(identifier_text(&inp.outpoint), "unknown"));
    let key = next_key(wid, "ofw-ui:tx-detail-in", tag, seen);
    let name = format!("Input {}", idx + 1);
    let box_rect = item.rect.translate(b.origin());
    let mut node = A11yNode::new(b.id_for_key(key.clone()), Role::Group, name, box_rect);
    node.description = Some(input_detail_desc(inp));
    let ids = [
        identifier("Outpoint", &inp.outpoint, Some(MAX_LABEL_CHARS), false),
        // This field carries no encoding tag, so even hex-looking addresses count in scalars.
        identifier("Address or script", &inp.address_or_script, None, false),
    ];
    let amount = sats_a11y_value(inp.value_sats);
    b.with_node(node, |b| emit_entry_parts(&key, amount, item, &ids, b));
}

fn emit_output_detail(
    wid: NodeId,
    out: &TxOutput,
    item: &SideBox,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let tag = format!("out-{}", out.index);
    let key = next_key(wid, "ofw-ui:tx-detail-out", tag, seen);
    let num = out.index.saturating_add(1);
    let addr = out.address.as_deref().unwrap_or("");
    let name = format!("Output {num}");
    let box_rect = item.rect.translate(b.origin());
    let mut node = A11yNode::new(b.id_for_key(key.clone()), Role::Group, name, box_rect);
    node.description = output_detail_desc(out, num);
    // The box paints the script only when the output has no address to paint.
    let script_painted = identifier_text(addr).is_empty();
    let ids = [
        identifier("Address", addr, Some(MAX_SCRIPT_CHARS), false),
        identifier(
            "Script",
            &out.script_hex,
            script_painted.then_some(MAX_SCRIPT_CHARS),
            true,
        ),
    ];
    let amount = sats_a11y_value(Some(out.value_sats));
    b.with_node(node, |b| emit_entry_parts(&key, amount, item, &ids, b));
}

fn identifier<'a>(
    name: &'static str,
    raw: &'a str,
    paint_limit: Option<usize>,
    hex: bool,
) -> Identifier<'a> {
    Identifier {
        name,
        raw: identifier_text(raw),
        paint_limit,
        hex,
    }
}

/// `emit_entry_parts` publishes what an input or output entry holds: its amount at the rows the box
/// paints it on, then its identifiers, each of which says whether the box paints it.
fn emit_entry_parts(
    key: &A11yKey,
    amount: A11yValue,
    item: &SideBox,
    ids: &[Identifier<'_>],
    b: &mut A11yBuilder,
) {
    let rows = item.rows(b.origin());
    let amount_id = b.id_for_key(key.clone().part("Amount"));
    let mut node = A11yNode::new(amount_id, Role::Text, "Amount", rows.value);
    node.value = Some(amount);
    b.add_leaf(node);
    for id in ids {
        emit_identifier(key, id, item, b);
    }
}

/// Use complete source strings only while matching two versions. Keeping a small
/// identifier per warning avoids retaining large strings in retired keys.
pub(super) fn match_warnings(old: &TxModel, ids: &[NodeId], new: &TxModel) -> Vec<NodeId> {
    let mut available: BTreeMap<&str, Vec<NodeId>> = BTreeMap::new();
    for (warn, &id) in old.warnings.iter().zip(ids).rev() {
        available.entry(warn).or_default().push(id);
    }
    new.warnings
        .iter()
        .map(|warn| {
            available
                .get_mut(warn.as_str())
                .and_then(Vec::pop)
                .unwrap_or_else(NodeId::next)
        })
        .collect()
}

fn emit_warning_detail(id: NodeId, warn: &str, bounds: Rect, b: &mut A11yBuilder) {
    use crate::access_escape::{a11y_name, TRUNCATED};
    const DETAIL_CHARS: usize = 65_536;
    let text = a11y_label(warn, "Warning");
    let key = A11yKey::model("ofw-ui:tx-detail-warn", id.raw());
    let mut node = A11yNode::new(b.id_for_key(key), Role::Text, "Transaction warning", bounds);
    if text.ends_with(TRUNCATED) {
        node.states.insert(crate::States::READ_ONLY);
        node.text = Some(crate::TextInfo {
            value: a11y_name("", warn, DETAIL_CHARS),
            ..crate::TextInfo::default()
        });
    }
    node.value = Some(A11yValue::Text(text));
    b.add_leaf(node);
}
