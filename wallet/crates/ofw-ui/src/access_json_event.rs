//! This module serializes [`A11yEvent`] values as canonical JSON objects.

use crate::access_id::NodeId;
use crate::access_tree::A11yEvent;
use crate::json_writer::JsonWriter;

pub(crate) fn write_event(w: &mut JsonWriter, event: &A11yEvent) {
    w.object(|w| match event {
        A11yEvent::FocusChanged(id) => write_id_event(w, "focus_changed", *id),
        A11yEvent::ActiveDescendantChanged { container, active } => {
            w.field("kind", |w| w.str("active_descendant_changed"));
            w.field("container", |w| w.u64(container.raw()));
            w.field("active", |w| w.opt_id(*active));
        }
        A11yEvent::NameChanged(id) => write_id_event(w, "name_changed", *id),
        A11yEvent::ValueChanged(id) => write_id_event(w, "value_changed", *id),
        A11yEvent::StateChanged(id) => write_id_event(w, "state_changed", *id),
        A11yEvent::SelectionChanged(id) => write_id_event(w, "selection_changed", *id),
        A11yEvent::Created(id) => write_id_event(w, "created", *id),
        A11yEvent::Destroyed(id) => write_id_event(w, "destroyed", *id),
        A11yEvent::Reordered(id) => write_id_event(w, "reordered", *id),
        A11yEvent::RowExpanded(id) => write_id_event(w, "row_expanded", *id),
        A11yEvent::RowCollapsed(id) => write_id_event(w, "row_collapsed", *id),
        other => write_payload_event(w, other),
    });
}

fn write_id_event(w: &mut JsonWriter, kind: &str, id: NodeId) {
    w.field("kind", |w| w.str(kind));
    w.field("id", |w| w.u64(id.raw()));
}

fn write_payload_event(w: &mut JsonWriter, event: &A11yEvent) {
    match event {
        A11yEvent::TextChanged {
            id,
            range,
            inserted,
        } => {
            write_range_text_event(w, "text_changed", *id, *range, "inserted", inserted);
        }
        A11yEvent::CaretChanged { id, caret } => {
            write_id_event(w, "caret_changed", *id);
            w.field("caret", |w| w.usize(*caret));
        }
        A11yEvent::SelectionTextChanged { id, selection } => {
            write_id_event(w, "selection_text_changed", *id);
            w.field("selection", |w| w.pair(*selection));
        }
        A11yEvent::CompositionUpdated { id, range, text } => {
            write_range_text_event(w, "composition_updated", *id, *range, "text", text);
        }
        A11yEvent::CompositionCommitted { id, text } => {
            write_id_event(w, "composition_committed", *id);
            w.field("text", |w| w.str(text));
        }
        A11yEvent::Announcement(ann) => write_announcement(w, ann),
        _ => {}
    }
}

fn write_announcement(w: &mut JsonWriter, ann: &crate::access_meta::Announcement) {
    w.field("kind", |w| w.str("announcement"));
    w.field("priority", |w| w.str(ann.priority.as_str()));
    w.field("text", |w| w.str(&ann.text));
}

fn write_range_text_event(
    w: &mut JsonWriter,
    kind: &str,
    id: NodeId,
    range: (usize, usize),
    field_name: &str,
    text: &str,
) {
    write_id_event(w, kind, id);
    w.field("range", |w| w.pair(range));
    w.field(field_name, |w| w.str(text));
}
