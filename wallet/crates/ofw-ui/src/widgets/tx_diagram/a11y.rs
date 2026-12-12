//! This module builds the semantic accessibility tree for [`super::TxDiagram`], linking
//! `flows_to` groups, scroll targets and a paginated `Linear details` group.

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::a11y_details::emit_details_group;
use super::layout::DiagramLayout;
use super::model::{compute_fee, tx_meta_line, TxFee, TxModel};
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role, States};
use crate::geometry::{Point, Rect};
use crate::widgets::sats::{format_fee_rate_tenths, sats_a11y_value};

pub(super) type TargetMap = RefCell<BTreeMap<NodeId, DiagramTarget>>;

#[derive(Clone, Copy)]
pub(super) enum DiagramTarget {
    ScrollSection(f32, f32),
    NextDetailPage,
}

struct EmitCtx<'a> {
    wid: NodeId,
    layout: &'a DiagramLayout,
    scrollable: bool,
    targets: &'a TargetMap,
}

const IN_LABELS: [&str; 5] = [
    "ofw-ui:tx-inputs",
    "Inputs",
    "Input count",
    "input",
    "inputs",
];
const OUT_LABELS: [&str; 5] = [
    "ofw-ui:tx-outputs",
    "Outputs",
    "Output count",
    "output",
    "outputs",
];

pub(super) fn build_diagram_a11y(
    widget_id: NodeId,
    name: &str,
    model: &TxModel,
    layout: &DiagramLayout,
    detail_page: usize,
    targets: &TargetMap,
    builder: &mut A11yBuilder,
) -> Option<NodeId> {
    targets.borrow_mut().clear();
    let scrollable = layout.max_scroll() > 0.0;
    let mut root = A11yNode::new(widget_id, Role::Group, name, builder.bounds(layout.size));
    if scrollable {
        root.states.insert(States::FOCUSABLE);
        root.actions.focus = true;
    }
    let ctx = EmitCtx {
        wid: widget_id,
        layout,
        scrollable,
        targets,
    };
    let mut ids = GroupIds::default();
    let clip = Rect::from_origin_size(Point::ZERO, layout.size);
    let root_id = builder.with_node(root, |b| {
        b.with_clip(clip, |b| ids = emit_sections(&ctx, model, detail_page, b));
    });
    wire_relations(builder, root_id, ids);
    Some(root_id)
}

fn emit_sections(
    ctx: &EmitCtx<'_>,
    model: &TxModel,
    detail_page: usize,
    b: &mut A11yBuilder,
) -> GroupIds {
    let db = ctx.layout.details_group.translate(b.origin());
    GroupIds {
        inputs: emit_count_group(
            ctx,
            IN_LABELS,
            model.inputs.len(),
            ctx.layout.inputs_group,
            b,
        ),
        tx: emit_tx_group(ctx, model, b),
        outputs: emit_count_group(
            ctx,
            OUT_LABELS,
            model.outputs.len(),
            ctx.layout.outputs_group,
            b,
        ),
        details: emit_details_group(ctx.wid, model, db, detail_page, ctx.targets, b),
    }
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
    ctx: &EmitCtx<'_>,
    labels: [&str; 5],
    count: usize,
    local_bounds: Rect,
    b: &mut A11yBuilder,
) -> Option<NodeId> {
    let [key_kind, group_name, leaf_name, singular, plural] = labels;
    let gid = b.id_for_key(A11yKey::model(key_kind, ctx.wid.raw()));
    let bounds = local_bounds.translate(b.origin());
    let mut group = A11yNode::new(gid, Role::Group, group_name, bounds);
    group.actions.scroll_to = ctx.scrollable;
    let live = b.with_node(group, |b| {
        let tid = b.id_for_key(A11yKey::model(key_kind, ctx.wid.raw()).part("count"));
        let mut leaf = A11yNode::new(tid, Role::Text, leaf_name, bounds);
        let word = if count == 1 { singular } else { plural };
        leaf.value = Some(match i64::try_from(count) {
            Ok(v) => A11yValue::int(v, format!("{count} {word}")),
            Err(_) => A11yValue::Text(format!("{count} {word}")),
        });
        b.add_leaf(leaf);
    });
    record_scroll_target(ctx, gid, live, local_bounds);
    Some(live)
}

fn emit_tx_group(ctx: &EmitCtx<'_>, model: &TxModel, b: &mut A11yBuilder) -> Option<NodeId> {
    let gid = b.id_for_key(A11yKey::model("ofw-ui:tx-summary", ctx.wid.raw()));
    let bounds = ctx.layout.tx_group.translate(b.origin());
    let mut group = A11yNode::new(gid, Role::Group, "Transaction", bounds);
    group.actions.scroll_to = ctx.scrollable;
    let live = b.with_node(group, |b| {
        emit_fee_leaf(ctx.wid, model, bounds, b);
        let mid = b.id_for_key(A11yKey::model("ofw-ui:tx-meta", ctx.wid.raw()));
        let mut meta = A11yNode::new(mid, Role::Text, "Transaction metadata", bounds);
        meta.value = Some(A11yValue::Text(tx_meta_line(model)));
        b.add_leaf(meta);
    });
    record_scroll_target(ctx, gid, live, ctx.layout.tx_group);
    Some(live)
}

fn record_scroll_target(ctx: &EmitCtx<'_>, raw: NodeId, live: NodeId, rect: Rect) {
    if !ctx.scrollable {
        return;
    }
    let sy = ctx.layout.scroll_y;
    let target = DiagramTarget::ScrollSection(rect.y + sy, rect.bottom() + sy);
    let mut map = ctx.targets.borrow_mut();
    map.insert(raw, target);
    map.insert(live, target);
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
