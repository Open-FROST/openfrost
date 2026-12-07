//! This module serializes an [`A11ySnapshot`] as canonical JSON for golden snapshot fixtures.

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_action::{Actions, CustomAction};
use crate::access_id::NodeId;
use crate::access_json_event::write_event;
use crate::access_meta::{LiveRegion, SetInfo, TableInfo};
use crate::access_role::A11yValue;
use crate::access_text::{Relations, TextAttributeRun, TextInfo};
use crate::geometry::Rect;
use crate::json_writer::JsonWriter;

pub(crate) fn snapshot_to_json(snapshot: &A11ySnapshot) -> String {
    let mut writer = JsonWriter::new();
    writer.object(|w| {
        w.field("revision", |w| w.u64(snapshot.revision));
        w.field("root", |w| w.u64(snapshot.root.raw()));
        w.field("focus", |w| w.opt_id(snapshot.focus));
        w.field("active_descendant", |w| {
            w.opt_id(snapshot.active_descendant)
        });
        w.field("nodes", |w| w.array(&snapshot.nodes, write_node));
        w.field("events", |w| w.array(&snapshot.events, write_event));
        if snapshot.locked {
            w.field("locked", |w| w.bool(true));
        }
    });
    writer.out.push('\n');
    writer.out
}

fn write_node(w: &mut JsonWriter, node: &A11yNode) {
    w.object(|w| {
        w.field("id", |w| w.u64(node.id.raw()));
        w.field("parent", |w| w.opt_id(node.parent));
        w.field("children", |w| w.id_list(&node.children));
        w.field("role", |w| w.str(node.role.as_str()));
        w.field("name", |w| w.str(&node.name));
        if let Some(desc) = &node.description {
            w.field("description", |w| w.str(desc));
        }
        if let Some(value) = &node.value {
            w.field("value", |w| write_value(w, value));
        }
        w.field("states", |w| w.str_list(&node.states.names()));
        w.field("actions", |w| write_actions(w, &node.actions));
        write_node_extras(w, node);
    });
}

fn write_node_extras(w: &mut JsonWriter, node: &A11yNode) {
    if !node.relations.is_empty() {
        w.field("relations", |w| write_relations(w, &node.relations));
    }
    w.field("bounds", |w| write_rect(w, node.bounds));
    if let Some(clip) = node.clip {
        w.field("clip", |w| write_rect(w, clip));
    }
    if let Some(text) = &node.text {
        w.field("text", |w| write_text_info(w, text));
    }
    if let Some(set_info) = node.set_info {
        w.field("set_info", |w| write_set_info(w, set_info));
    }
    if let Some(table_info) = node.table_info {
        w.field("table_info", |w| write_table_info(w, table_info));
    }
    if let Some(live) = node.live {
        w.field("live", |w| write_live(w, live));
    }
}

fn write_value(w: &mut JsonWriter, value: &A11yValue) {
    w.object(|w| match value {
        A11yValue::Text(text) => {
            w.field("kind", |w| w.str("text"));
            w.field("text", |w| w.str(text));
        }
        A11yValue::Int { value, text } => {
            w.field("kind", |w| w.str("int"));
            w.field("value", |w| write_opt_i64(w, *value));
            w.field("text", |w| w.str(text));
        }
        A11yValue::Bool(flag) => {
            w.field("kind", |w| w.str("bool"));
            w.field("value", |w| w.bool(*flag));
        }
        A11yValue::Range {
            value,
            min,
            max,
            step,
            text,
        } => write_range_fields(w, *value, *min, *max, *step, text),
    });
}

fn write_opt_i64(w: &mut JsonWriter, value: Option<i64>) {
    match value {
        Some(n) => w.i64(n),
        None => w.null(),
    }
}

fn write_range_fields(
    w: &mut JsonWriter,
    value: Option<f64>,
    min: f64,
    max: f64,
    step: f64,
    text: &str,
) {
    w.field("kind", |w| w.str("range"));
    w.field("value", |w| match value {
        Some(v) => w.f64(v),
        None => w.null(),
    });
    w.field("min", |w| w.f64(min));
    w.field("max", |w| w.f64(max));
    w.field("step", |w| w.f64(step));
    w.field("text", |w| w.str(text));
}

fn write_actions(w: &mut JsonWriter, actions: &Actions) {
    w.object(|w| {
        w.field("standard", |w| w.str_list(&actions.standard_names()));
        if !actions.custom.is_empty() {
            w.field("custom", |w| w.array(&actions.custom, write_custom_action));
        }
    });
}

fn write_custom_action(w: &mut JsonWriter, action: &CustomAction) {
    w.object(|w| {
        w.field("id", |w| w.str(&action.id));
        w.field("name", |w| w.str(&action.name));
    });
}

fn write_relations(w: &mut JsonWriter, rel: &Relations) {
    w.object(|w| {
        write_opt_ids(w, "labelled_by", &rel.labelled_by);
        write_opt_ids(w, "described_by", &rel.described_by);
        write_opt_ids(w, "controls", &rel.controls);
        write_opt_ids(w, "owns", &rel.owns);
        if let Some(active) = rel.active_descendant {
            w.field("active_descendant", |w| w.u64(active.raw()));
        }
        write_opt_ids(w, "flows_to", &rel.flows_to);
        write_opt_ids(w, "headers", &rel.headers);
        write_opt_ids(w, "error_message", &rel.error_message);
        write_opt_ids(w, "details", &rel.details);
    });
}

fn write_opt_ids(w: &mut JsonWriter, name: &str, ids: &[NodeId]) {
    if !ids.is_empty() {
        w.field(name, |w| w.id_list(ids));
    }
}

fn write_rect(w: &mut JsonWriter, rect: Rect) {
    w.object(|w| {
        w.field("x", |w| w.f64(f64::from(rect.x)));
        w.field("y", |w| w.f64(f64::from(rect.y)));
        w.field("w", |w| w.f64(f64::from(rect.w)));
        w.field("h", |w| w.f64(f64::from(rect.h)));
    });
}

fn write_text_info(w: &mut JsonWriter, text: &TextInfo) {
    w.object(|w| {
        w.field("value", |w| w.str(&text.value));
        w.field("selection", |w| w.pair(text.selection));
        w.field("caret", |w| w.usize(text.caret));
        if let Some(marked) = text.marked_range {
            w.field("marked_range", |w| w.pair(marked));
        }
        if !text.attributes.is_empty() {
            w.field("attributes", |w| w.array(&text.attributes, write_attr_run));
        }
        if !text.char_bounds.is_empty() {
            w.field("char_bounds", |w| {
                w.array(&text.char_bounds, |w, rect| write_rect(w, *rect));
            });
        }
    });
}

fn write_attr_run(w: &mut JsonWriter, run: &TextAttributeRun) {
    w.object(|w| {
        w.field("start", |w| w.usize(run.start));
        w.field("end", |w| w.usize(run.end));
        w.field("bold", |w| w.bool(run.bold));
        w.field("underline", |w| w.bool(run.underline));
        w.field("invalid", |w| w.bool(run.invalid));
    });
}

fn write_set_info(w: &mut JsonWriter, info: SetInfo) {
    w.object(|w| {
        w.field("position", |w| w.usize(info.position));
        w.field("size", |w| w.usize(info.size));
    });
}

fn write_table_info(w: &mut JsonWriter, info: TableInfo) {
    w.object(|w| {
        w.field("rows", |w| w.usize(info.rows));
        w.field("cols", |w| w.usize(info.cols));
        if let Some(row) = info.row {
            w.field("row", |w| w.usize(row));
        }
        if let Some(col) = info.col {
            w.field("col", |w| w.usize(col));
        }
        w.field("row_span", |w| w.usize(info.row_span));
        w.field("col_span", |w| w.usize(info.col_span));
        if let Some(sort) = info.sort {
            w.field("sort", |w| w.str(sort.as_str()));
        }
    });
}

fn write_live(w: &mut JsonWriter, live: LiveRegion) {
    w.object(|w| {
        w.field("politeness", |w| w.str(live.politeness.as_str()));
        w.field("atomic", |w| w.bool(live.atomic));
        w.field("relevant", |w| {
            w.object(|w| {
                w.field("additions", |w| w.bool(live.relevant.additions));
                w.field("removals", |w| w.bool(live.relevant.removals));
                w.field("text", |w| w.bool(live.relevant.text));
            });
        });
    });
}
