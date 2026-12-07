//! `holds_secret` reads every text a snapshot carries, in its nodes and its pending events. The
//! `Debug` form of a snapshot hides values and event text, so a search of that form misses a leak.

#![allow(dead_code)]

use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, A11yValue};

/// `holds_secret` reports whether any text in `snap` contains `secret`: a node's text or a pending
/// event's text.
pub fn holds_secret(snap: &A11ySnapshot, secret: &str) -> bool {
    let nodes = snap.nodes.iter().flat_map(node_texts);
    let mut texts = nodes.chain(snap.events.iter().filter_map(event_text));
    texts.any(|text| text.contains(secret))
}

/// `events_hold_secret` reports whether the text of any event in `events` contains `secret`.
pub fn events_hold_secret(events: &[A11yEvent], secret: &str) -> bool {
    let mut texts = events.iter().filter_map(event_text);
    texts.any(|text| text.contains(secret))
}

/// `node_texts` lists every text `node` carries: its name, description, value and text, and the
/// id and name of each custom action.
pub fn node_texts(node: &A11yNode) -> Vec<&str> {
    let mut texts = vec![node.name.as_str()];
    texts.extend(node.description.as_deref());
    texts.extend(node.value.as_ref().and_then(value_text));
    texts.extend(node.text.as_ref().map(|text| text.value.as_str()));
    for action in &node.actions.custom {
        texts.extend([action.id.as_str(), action.name.as_str()]);
    }
    texts
}

/// `value_text` gives the text a value carries, or `None` for a toggle.
fn value_text(value: &A11yValue) -> Option<&str> {
    match value {
        A11yValue::Text(text) => Some(text),
        A11yValue::Int { text, .. } | A11yValue::Range { text, .. } => Some(text),
        A11yValue::Bool(_) => None,
    }
}

/// `event_text` gives the text `event` carries, or `None` for an event without text. It names every
/// kind of event, so a new kind must say whether it carries text.
pub fn event_text(event: &A11yEvent) -> Option<&str> {
    match event {
        A11yEvent::TextChanged { inserted, .. } => Some(inserted),
        A11yEvent::CompositionUpdated { text, .. } => Some(text),
        A11yEvent::CompositionCommitted { text, .. } => Some(text),
        A11yEvent::Announcement(announcement) => Some(&announcement.text),
        A11yEvent::FocusChanged(_)
        | A11yEvent::ActiveDescendantChanged { .. }
        | A11yEvent::NameChanged(_)
        | A11yEvent::ValueChanged(_)
        | A11yEvent::StateChanged(_)
        | A11yEvent::SelectionChanged(_)
        | A11yEvent::Created(_)
        | A11yEvent::Destroyed(_)
        | A11yEvent::Reordered(_)
        | A11yEvent::CaretChanged { .. }
        | A11yEvent::SelectionTextChanged { .. }
        | A11yEvent::RowExpanded(_)
        | A11yEvent::RowCollapsed(_) => None,
    }
}
