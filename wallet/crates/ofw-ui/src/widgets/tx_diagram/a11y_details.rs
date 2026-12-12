//! This module emits fairly partitioned, paginated and durably keyed `Linear details` nodes for
//! [`super::TxDiagram`].

use std::collections::BTreeMap;

use super::a11y::{DiagramTarget, TargetMap};
use super::model::{
    input_detail_desc, output_detail_desc, safe_or, TxInput, TxModel, TxOutput,
    MAX_A11Y_DETAIL_NODES,
};
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role};
use crate::geometry::Rect;
use crate::widgets::sats::sats_a11y_value;

const MAX_WARNING_SLOTS: usize = MAX_A11Y_DETAIL_NODES / 4;

#[derive(Clone, Copy)]
struct PageBudget {
    warn_cap: usize,
    in_start: usize,
    in_take: usize,
    out_start: usize,
    out_take: usize,
    omitted: usize,
    page: usize,
    total_pages: usize,
}

pub(super) fn detail_page_count(model: &TxModel) -> usize {
    let total = model
        .inputs
        .len()
        .saturating_add(model.outputs.len())
        .saturating_add(model.warnings.len());
    if total <= MAX_A11Y_DETAIL_NODES {
        return 1;
    }
    let warn_slots = model.warnings.len().min(MAX_WARNING_SLOTS);
    let per_page = MAX_A11Y_DETAIL_NODES.saturating_sub(warn_slots + 1).max(1);
    let (in_cap, out_cap) = split_io_budget(model.inputs.len(), model.outputs.len(), per_page);
    let in_pages = model.inputs.len().div_ceil(in_cap.max(1)).max(1);
    let out_pages = model.outputs.len().div_ceil(out_cap.max(1)).max(1);
    in_pages.max(out_pages)
}

pub(super) fn emit_details_group(
    wid: NodeId,
    model: &TxModel,
    bounds: Rect,
    page: usize,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-details", wid.raw()));
    let group = A11yNode::new(gid, Role::Group, "Linear details", bounds);
    let budget = compute_budget(model, page);
    let live = b.with_node(group, |b| {
        emit_page_nodes(wid, model, bounds, budget, targets, b)
    });
    Some(live)
}

fn compute_budget(model: &TxModel, page: usize) -> PageBudget {
    let total = model
        .inputs
        .len()
        .saturating_add(model.outputs.len())
        .saturating_add(model.warnings.len());
    if total <= MAX_A11Y_DETAIL_NODES {
        return full_budget(model);
    }
    let warn_cap = model.warnings.len().min(MAX_WARNING_SLOTS);
    let rem = MAX_A11Y_DETAIL_NODES.saturating_sub(warn_cap + 1);
    let (in_per, out_per) = split_io_budget(model.inputs.len(), model.outputs.len(), rem);
    let total_pages = detail_page_count(model);
    let p = page % total_pages;
    let in_start = p.saturating_mul(in_per).min(model.inputs.len());
    let out_start = p.saturating_mul(out_per).min(model.outputs.len());
    let in_take = model.inputs.len().saturating_sub(in_start).min(in_per);
    let out_take = model.outputs.len().saturating_sub(out_start).min(out_per);
    PageBudget {
        warn_cap,
        in_start,
        in_take,
        out_start,
        out_take,
        omitted: total.saturating_sub(warn_cap + in_take + out_take),
        page: p,
        total_pages,
    }
}

fn full_budget(model: &TxModel) -> PageBudget {
    PageBudget {
        warn_cap: model.warnings.len(),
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
    let half = rem / 2;
    let mut out_cap = outputs.min(half);
    let mut in_cap = inputs.min(rem.saturating_sub(out_cap));
    let left = rem.saturating_sub(in_cap + out_cap);
    if left > 0 {
        let extra_out = outputs.saturating_sub(out_cap).min(left);
        out_cap += extra_out;
        let extra_in = inputs.saturating_sub(in_cap).min(left - extra_out);
        in_cap += extra_in;
    }
    (in_cap, out_cap)
}

fn emit_page_nodes(
    wid: NodeId,
    model: &TxModel,
    bounds: Rect,
    budget: PageBudget,
    targets: &TargetMap,
    b: &mut A11yBuilder,
) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for warn in model.warnings.iter().take(budget.warn_cap) {
        emit_warning_detail(wid, warn, bounds, &mut seen, b);
    }
    let in_slice = &model.inputs[budget.in_start..budget.in_start + budget.in_take];
    for (offset, inp) in in_slice.iter().enumerate() {
        emit_input_detail(wid, budget.in_start + offset, inp, bounds, &mut seen, b);
    }
    let out_slice = &model.outputs[budget.out_start..budget.out_start + budget.out_take];
    for out in out_slice {
        emit_output_detail(wid, out, bounds, &mut seen, b);
    }
    if budget.omitted > 0 {
        emit_overflow_detail(wid, budget, bounds, targets, b);
    }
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

fn emit_input_detail(
    wid: NodeId,
    idx: usize,
    inp: &TxInput,
    bounds: Rect,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let part = unique_key(format!("in-{}", safe_or(&inp.outpoint, "unknown")), seen);
    let key = A11yKey::model("ofw-ui:tx-detail-in", wid.raw()).part(part);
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

fn emit_output_detail(
    wid: NodeId,
    out: &TxOutput,
    bounds: Rect,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let part = unique_key(format!("out-{}", out.index), seen);
    let key = A11yKey::model("ofw-ui:tx-detail-out", wid.raw()).part(part);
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

fn emit_warning_detail(
    wid: NodeId,
    warn: &str,
    bounds: Rect,
    seen: &mut BTreeMap<String, usize>,
    b: &mut A11yBuilder,
) {
    let text = safe_or(warn, "Warning");
    let part = unique_key(format!("warn-{text}"), seen);
    let key = A11yKey::model("ofw-ui:tx-detail-warn", wid.raw()).part(part);
    let mut node = A11yNode::new(b.id_for_key(key), Role::Text, "Transaction warning", bounds);
    node.value = Some(A11yValue::Text(text));
    b.add_leaf(node);
}

fn unique_key(base: String, seen: &mut BTreeMap<String, usize>) -> String {
    let n = seen.entry(base.clone()).or_insert(0);
    let out = if *n == 0 {
        base
    } else {
        format!("{base}#{}", *n)
    };
    *n += 1;
    out
}
