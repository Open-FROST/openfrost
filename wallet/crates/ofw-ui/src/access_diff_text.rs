//! This module diffs [`TextInfo`] snapshots to emit text, caret, selection and IME composition
//! events in Unicode scalar coordinates.

use crate::access_id::NodeId;
use crate::access_text::TextInfo;
use crate::access_tree::A11yEvent;

pub(crate) fn diff_text(
    id: NodeId,
    (old, new): (&TextInfo, &TextInfo),
    explicit: &[A11yEvent],
    ime_commit: bool,
    events: &mut Vec<A11yEvent>,
) {
    diff_text_value(id, old, new, explicit, events);
    diff_caret_and_selection(id, old, new, explicit, events);
    diff_composition(id, old, new, explicit, events);
    if ime_commit {
        diff_commit(id, old, new, explicit, events);
    }
}

fn diff_text_value(
    id: NodeId,
    old: &TextInfo,
    new: &TextInfo,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    if old.value == new.value {
        return;
    }
    let (range, inserted) = scalar_diff(&old.value, &new.value);
    if !has_explicit(explicit, id, |ev| {
        matches!(ev, A11yEvent::TextChanged { .. })
    }) {
        events.push(A11yEvent::TextChanged {
            id,
            range,
            inserted,
        });
    }
}

fn diff_caret_and_selection(
    id: NodeId,
    old: &TextInfo,
    new: &TextInfo,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    if old.caret != new.caret
        && !has_explicit(explicit, id, |ev| {
            matches!(ev, A11yEvent::CaretChanged { .. })
        })
    {
        events.push(A11yEvent::CaretChanged {
            id,
            caret: new.caret,
        });
    }
    if old.selection != new.selection
        && !has_explicit(explicit, id, |ev| {
            matches!(ev, A11yEvent::SelectionTextChanged { .. })
        })
    {
        events.push(A11yEvent::SelectionTextChanged {
            id,
            selection: new.selection,
        });
    }
}

fn diff_composition(
    id: NodeId,
    old: &TextInfo,
    new: &TextInfo,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    let Some(range) = new.marked_range else {
        return;
    };
    if (old.marked_range != new.marked_range || old.value != new.value)
        && !has_explicit(explicit, id, |ev| {
            matches!(ev, A11yEvent::CompositionUpdated { .. })
        })
    {
        let text = new.slice(range).unwrap_or_default().to_string();
        events.push(A11yEvent::CompositionUpdated { id, range, text });
    }
}

fn diff_commit(
    id: NodeId,
    old: &TextInfo,
    new: &TextInfo,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    let (Some(old_range), None) = (old.marked_range, new.marked_range) else {
        return;
    };
    if has_explicit(explicit, id, |ev| {
        matches!(ev, A11yEvent::CompositionCommitted { .. })
    }) {
        return;
    }
    if let Some(text) = committed_slice(old, new, old_range) {
        events.push(A11yEvent::CompositionCommitted { id, text });
    }
}

fn committed_slice(old: &TextInfo, new: &TextInfo, old_range: (usize, usize)) -> Option<String> {
    let old_prefix = old.slice((0, old_range.0))?;
    let old_suffix = old.slice((old_range.1, old.scalar_len()))?;
    let tail = old.scalar_len().saturating_sub(old_range.1);
    let new_len = new.scalar_len();
    if new_len < old_range.0 + tail {
        return None;
    }
    let new_prefix = new.slice((0, old_range.0))?;
    let new_suffix = new.slice((new_len - tail, new_len))?;
    if new_prefix != old_prefix || new_suffix != old_suffix {
        return None;
    }
    let committed = new.slice((old_range.0, new_len - tail))?;
    (!committed.is_empty()).then(|| committed.to_string())
}

fn has_explicit(explicit: &[A11yEvent], target: NodeId, pred: impl Fn(&A11yEvent) -> bool) -> bool {
    explicit
        .iter()
        .any(|ev| event_node(ev) == Some(target) && pred(ev))
}

fn event_node(ev: &A11yEvent) -> Option<NodeId> {
    match ev {
        A11yEvent::TextChanged { id, .. }
        | A11yEvent::CaretChanged { id, .. }
        | A11yEvent::SelectionTextChanged { id, .. }
        | A11yEvent::CompositionUpdated { id, .. }
        | A11yEvent::CompositionCommitted { id, .. } => Some(*id),
        _ => None,
    }
}

fn scalar_diff(old: &str, new: &str) -> ((usize, usize), String) {
    let old_chars: Vec<char> = old.chars().collect();
    let new_chars: Vec<char> = new.chars().collect();
    let prefix = old_chars
        .iter()
        .zip(&new_chars)
        .take_while(|(a, b)| a == b)
        .count();
    let mut old_end = old_chars.len();
    let mut new_end = new_chars.len();
    while old_end > prefix && new_end > prefix && old_chars[old_end - 1] == new_chars[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }
    (
        (prefix, old_end),
        new_chars[prefix..new_end].iter().collect(),
    )
}
