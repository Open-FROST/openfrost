//! This module emits fairly partitioned, paginated and durably keyed `Linear details` nodes for
//! [`super::TxDiagram`].

use std::collections::BTreeMap;

use super::a11y::{DiagramTarget, TargetMap};
use super::layout::DiagramLayout;
use super::model::{
    fee_a11y_parts, input_detail_desc, output_detail_desc, safe_or, TxInput, TxModel, TxOutput,
    MAX_A11Y_DETAIL_NODES,
};
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role};
use crate::geometry::Rect;
use crate::widgets::sats::sats_a11y_value;

const MAX_WARNING_SLOTS: usize = MAX_A11Y_DETAIL_NODES / 4;

#[derive(Clone, Copy)]
struct PageBudget {
    warn_start: usize,
    warn_take: usize,
    in_start: usize,
    in_take: usize,
    out_start: usize,
    out_take: usize,
    omitted: usize,
    page: usize,
    total_pages: usize,
}

fn entry_total(model: &TxModel) -> usize {
    model
        .inputs
        .len()
        .saturating_add(model.outputs.len())
        .saturating_add(model.warnings.len())
}

fn per_page_caps(model: &TxModel) -> (usize, usize, usize) {
    let rem = MAX_A11Y_DETAIL_NODES.saturating_sub(2).max(1);
    let mut warn_per = model.warnings.len().min(MAX_WARNING_SLOTS);
    let (in_per, out_per) = split_io_budget(
        model.inputs.len(),
        model.outputs.len(),
        rem.saturating_sub(warn_per),
    );
    let spare = rem.saturating_sub(warn_per + in_per + out_per);
    warn_per += model.warnings.len().saturating_sub(warn_per).min(spare);
    (warn_per, in_per, out_per)
}

pub(super) fn detail_page_count(model: &TxModel) -> usize {
    if entry_total(model).saturating_add(1) <= MAX_A11Y_DETAIL_NODES {
        return 1;
    }
    let (warn_per, in_per, out_per) = per_page_caps(model);
    let wp = model.warnings.len().div_ceil(warn_per.max(1)).max(1);
    let ip = model.inputs.len().div_ceil(in_per.max(1)).max(1);
    let op = model.outputs.len().div_ceil(out_per.max(1)).max(1);
    wp.max(ip).max(op)
}

pub(super) fn emit_details_group(
    wid: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
    page: usize,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-details", wid.raw()));
    let bounds = layout.details_group.translate(b.origin());
    let group = A11yNode::new(gid, Role::Group, "Linear details", bounds);
    let budget = compute_budget(model, page);
    let live = b.with_node(group, |b| {
        emit_page_nodes(wid, model, layout, budget, targets, b)
    });
    Some(live)
}

fn compute_budget(model: &TxModel, page: usize) -> PageBudget {
    let total = entry_total(model);
    if total.saturating_add(1) <= MAX_A11Y_DETAIL_NODES {
        return full_budget(model);
    }
    let (warn_per, in_per, out_per) = per_page_caps(model);
    let total_pages = detail_page_count(model);
    let p = page % total_pages;
    let warn_start = p.saturating_mul(warn_per).min(model.warnings.len());
    let in_start = p.saturating_mul(in_per).min(model.inputs.len());
    let out_start = p.saturating_mul(out_per).min(model.outputs.len());
    let warn_take = model
        .warnings
        .len()
        .saturating_sub(warn_start)
        .min(warn_per);
    let in_take = model.inputs.len().saturating_sub(in_start).min(in_per);
    let out_take = model.outputs.len().saturating_sub(out_start).min(out_per);
    PageBudget {
        warn_start,
        warn_take,
        in_start,
        in_take,
        out_start,
        out_take,
        omitted: total.saturating_sub(warn_take + in_take + out_take),
        page: p,
        total_pages,
    }
}

fn full_budget(model: &TxModel) -> PageBudget {
    PageBudget {
        warn_start: 0,
        warn_take: model.warnings.len(),
        in_start: 0,
        in_take: model.inputs.len(),
        out_start: 0,
        out_take: model.outputs.len(),
        omitted: 0,
        page: 0,
        total_pages: 1,
    }
}

fn split_io_budget(inputs: usize, outputs: usize, rem: usize) -> (usize, usize) {
    let mut out_cap = outputs.min(rem / 2);
    let mut in_cap = inputs.min(rem.saturating_sub(out_cap));
    let left = rem.saturating_sub(in_cap + out_cap);
    let extra_out = outputs.saturating_sub(out_cap).min(left);
    out_cap += extra_out;
    in_cap += inputs.saturating_sub(in_cap).min(left - extra_out);
    (in_cap, out_cap)
}

fn emit_page_nodes(
    wid: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
    budget: PageBudget,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let tx_bounds = layout.tx_group.translate(b.origin());
    emit_fee_detail(wid, model, tx_bounds, b);
    let warns = &model.warnings[budget.warn_start..budget.warn_start + budget.warn_take];
    for warn in warns {
        emit_warning_detail(wid, warn, tx_bounds, &mut seen, b);
    }
    emit_io_details(wid, model, layout, budget, &mut seen, b);
    if budget.omitted > 0 {
        let pb = layout
            .in_pager_rect
            .or(layout.out_pager_rect)
            .unwrap_or(layout.tx_group)
            .translate(b.origin());
        emit_overflow_detail(wid, budget, pb, targets, b);
    }
}

fn emit_io_details(
    wid: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
    budget: PageBudget,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let in_slice = &model.inputs[budget.in_start..budget.in_start + budget.in_take];
    for (offset, inp) in in_slice.iter().enumerate() {
        let idx = budget.in_start + offset;
        let bounds = input_detail_bounds(layout, idx).translate(b.origin());
        emit_input_detail(wid, idx, inp, bounds, seen, b);
    }
    let out_slice = &model.outputs[budget.out_start..budget.out_start + budget.out_take];
    for (offset, out) in out_slice.iter().enumerate() {
        let idx = budget.out_start + offset;
        let bounds = output_detail_bounds(layout, idx).translate(b.origin());
        emit_output_detail(wid, out, bounds, seen, b);
    }
}

fn input_detail_bounds(layout: &DiagramLayout, idx: usize) -> Rect {
    idx.checked_sub(layout.in_start)
        .filter(|&s| s < layout.in_shown)
        .and_then(|s| layout.input_rects.get(s).copied())
        .unwrap_or(layout.inputs_group)
}

fn output_detail_bounds(layout: &DiagramLayout, idx: usize) -> Rect {
    idx.checked_sub(layout.out_start)
        .filter(|&s| s < layout.out_shown)
        .and_then(|s| layout.output_rects.get(s).copied())
        .unwrap_or(layout.outputs_group)
}

fn emit_fee_detail(wid: NodeId, model: &TxModel, bounds: Rect, b: &mut A11yBuilder) {
    let fid = b.id_for_key(A11yKey::model("ofw-ui:tx-detail-fee", wid.raw()));
    let mut leaf = A11yNode::new(fid, Role::Text, "Transaction fee", bounds);
    let (val, desc) = fee_a11y_parts(model);
    (leaf.value, leaf.description) = (Some(val), desc);
    b.add_leaf(leaf);
}

fn emit_overflow_detail(
    wid: NodeId,
    budget: PageBudget,
    bounds: Rect,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) {
    let oid = b.id_for_key(A11yKey::model("ofw-ui:tx-detail-overflow", wid.raw()));
    let mut leaf = A11yNode::new(oid, Role::Button, "Additional entries", bounds);
    leaf.actions.press = true;
    let msg = format!(
        "Page {} of {}. {} additional transaction entries omitted. Activate for next page.",
        budget.page + 1,
        budget.total_pages,
        budget.omitted
    );
    leaf.value = Some(A11yValue::Text(msg));
    let live = b.add_leaf(leaf);
    let mut map = targets.borrow_mut();
    map.insert(oid, DiagramTarget::NextDetailPage);
    map.insert(live, DiagramTarget::NextDetailPage);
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
        b.id_for_key(key),
        Role::Text,
        format!("Input {}", idx + 1),
        bounds,
    );
    (node.value, node.description) = (
        Some(sats_a11y_value(inp.value_sats)),
        Some(input_detail_desc(inp)),
    );
    b.add_leaf(node);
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
    let num = out.index.saturating_add(1);
    let mut node = A11yNode::new(
        b.id_for_key(key),
        Role::Text,
        format!("Output {num}"),
        bounds,
    );
    (node.value, node.description) = (
        Some(sats_a11y_value(Some(out.value_sats))),
        Some(output_detail_desc(out, num)),
    );
    b.add_leaf(node);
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
