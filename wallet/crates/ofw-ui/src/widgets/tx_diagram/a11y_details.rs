//! This module emits the `Linear details` of [`super::TxDiagram`]: the fee, then the warnings,
//! inputs and outputs the current page paints, each at its painted rect, and a node at each pager
//! that turns the same page the pointer pagers turn.

use std::collections::BTreeMap;

use super::a11y::{record_scroll_target, DiagramTarget, EmitCtx, TargetMap};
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
    ctx: &EmitCtx<'_>,
    model: &TxModel,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let (wid, layout) = (ctx.wid, ctx.layout);
    // After set_model the details wait for a layout cut for the new model.
    let spec = layout.spec;
    let warns = spec.warnings.shown_of(&model.warnings)?;
    let keys = spec.warnings.shown_of(ctx.warning_keys)?;
    let sides = (
        spec.inputs.shown_of(&model.inputs)?,
        spec.outputs.shown_of(&model.outputs)?,
    );
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-details", wid.raw()));
    let bounds = layout.details_group.translate(b.origin());
    let mut group = A11yNode::new(gid, Role::Group, "Linear details", bounds);
    group.actions.scroll_to = ctx.scrollable;
    let live = b.with_node(group, |b| {
        emit_fee_detail(wid, model, layout.card.fee.translate(b.origin()), b);
        for ((warn, part), block) in warns.iter().zip(keys).zip(&layout.card.warnings) {
            let key = A11yKey::model("ofw-ui:tx-detail-warn", wid.raw()).part(part);
            emit_warning_detail(key, warn, block, layout.card.scale, b);
        }
        emit_io_details(ctx, sides, &mut BTreeMap::new(), b);
        emit_pager_details(wid, layout, ctx.targets, b);
    });
    record_scroll_target(ctx, gid, live, layout.details_group);
    Some(live)
}

/// `emit_io_details` publishes the inputs and outputs the page shows, `sides`, at their boxes.
fn emit_io_details(
    ctx: &EmitCtx<'_>,
    (inputs, outputs): (&[TxInput], &[TxOutput]),
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let layout = ctx.layout;
    let first = layout.spec.inputs.start;
    for (offset, (inp, item)) in inputs.iter().zip(&layout.inputs).enumerate() {
        emit_input_detail(ctx, first + offset, inp, item, seen, b);
    }
    for (out, item) in outputs.iter().zip(&layout.outputs) {
        emit_output_detail(ctx, out, item, seen, b);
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
    let slots = PAGER_KEYS.iter().zip(layout.pager_slots(b.origin()));
    for (key, rect) in slots.filter_map(|(key, rect)| Some((key, rect?))) {
        let oid = b.id_for_key(A11yKey::model(*key, wid.raw()));
        let bounds = rect.translate(b.origin());
        let mut leaf = A11yNode::new(oid, Role::Button, "Additional entries", bounds);
        leaf.actions.press = true;
        leaf.value = Some(A11yValue::Text(msg.clone().into()));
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
    ctx: &EmitCtx<'_>,
    idx: usize,
    inp: &TxInput,
    item: &SideBox,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let tag = format!("in-{}", safe_or(identifier_text(&inp.outpoint), "unknown"));
    let key = next_key(ctx.wid, "ofw-ui:tx-detail-in", tag, seen);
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
    node.actions.scroll_to = ctx.scrollable;
    let raw = node.id;
    let live = b.with_node(node, |b| emit_entry_parts(&key, amount, item, &ids, b));
    record_scroll_target(ctx, raw, live, item.rect);
}

fn emit_output_detail(
    ctx: &EmitCtx<'_>,
    out: &TxOutput,
    item: &SideBox,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let tag = format!("out-{}", out.index);
    let key = next_key(ctx.wid, "ofw-ui:tx-detail-out", tag, seen);
    let num = out.index.saturating_add(1);
    let addr = out.address.as_deref().unwrap_or("");
    let name = format!("Output {num}");
    let box_rect = item.rect.translate(b.origin());
    let mut node = A11yNode::new(b.id_for_key(key.clone()), Role::Group, name, box_rect);
    node.description = output_detail_desc(out, num);
    let ids = output_ids(addr, &out.script_hex);
    let amount = sats_a11y_value(Some(out.value_sats));
    node.actions.scroll_to = ctx.scrollable;
    let raw = node.id;
    let live = b.with_node(node, |b| emit_entry_parts(&key, amount, item, &ids, b));
    record_scroll_target(ctx, raw, live, item.rect);
}

fn output_ids<'a>(addr: &'a str, script: &'a str) -> [Identifier<'a>; 2] {
    // The box paints the script only when the output has no address to paint.
    let script_painted = identifier_text(addr).is_empty();
    [
        identifier("Address", addr, Some(MAX_SCRIPT_CHARS), false),
        identifier(
            "Script",
            script,
            script_painted.then_some(MAX_SCRIPT_CHARS),
            true,
        ),
    ]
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

/// Compute keys when warnings change. Count duplicates across all pages.
/// A digest keeps the complete warning out of the map of retired keys.
pub(super) fn warning_keys(model: &TxModel) -> Vec<String> {
    use sha2::{Digest, Sha256};
    let mut seen = BTreeMap::new();
    model
        .warnings
        .iter()
        .map(|warn| {
            #[cfg(test)]
            tests::HASHES.set(tests::HASHES.get() + 1);
            let digest = Sha256::digest(warn.as_bytes());
            let count = seen.entry(digest).or_insert(0_usize);
            *count += 1;
            format!("{digest:x}-{count}")
        })
        .collect()
}

fn emit_warning_detail(
    key: A11yKey,
    warn: &str,
    block: &super::measure::TextBlock,
    scale: f32,
    b: &mut A11yBuilder,
) {
    use super::warning;
    use crate::access_escape::TRUNCATED;
    let rect = block.rect.translate(b.origin());
    let bounds = warning::visible(rect, b.clip().unwrap_or(rect), scale);
    let text = a11y_label(warn, "Warning");
    let mut node = A11yNode::new(b.id_for_key(key), Role::Text, "Transaction warning", bounds);
    if text.ends_with(TRUNCATED) {
        node.states.insert(crate::States::READ_ONLY);
        node.text = Some(warning::details(warn, block, rect.origin(), bounds, scale));
    }
    node.value = Some(A11yValue::Text(text));
    b.add_leaf(node);
}

#[cfg(test)]
mod tests {
    use super::TxModel;
    use crate::TxDiagram;

    thread_local! {
        pub(super) static HASHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn unchanged_warnings_skip_hashing_on_model_replacement() {
        let mut model = TxModel {
            version: 2,
            lock_time: 0,
            rbf_signaled: false,
            weight_wu: None,
            inputs: vec![],
            outputs: vec![],
            warnings: vec!["High fee".into(), "Change".into(), "Change".into()],
        };
        HASHES.set(0);
        let mut diagram = TxDiagram::new(model.clone());
        let mut old = diagram.warning_keys.clone();
        assert_eq!(HASHES.get(), model.warnings.len());
        HASHES.set(0);
        model.weight_wu = Some(400);
        diagram.set_model(model.clone());
        assert_eq!(HASHES.get(), 0);
        assert_eq!(diagram.warning_keys, old);
        model.warnings.swap(0, 1);
        diagram.set_model(model);
        old.swap(0, 1);
        assert_eq!(diagram.warning_keys, old);
    }
}
