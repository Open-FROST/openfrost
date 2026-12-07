//! This module compares snapshots bit for bit, so the diff can tell whether anything a bridge
//! reads changed beyond the events.

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_role::A11yValue;
use crate::access_text::TextInfo;
use crate::geometry::Rect;

/// `snapshot_changed` reports whether `next` differs from `prev` in its nodes, its focus, its
/// active descendant or its lock. A lock that starts or ends is a change, even when the tree looks
/// the same.
pub(crate) fn snapshot_changed(prev: &A11ySnapshot, next: &A11ySnapshot) -> bool {
    !nodes_equal(&prev.nodes, &next.nodes)
        || prev.focus != next.focus
        || prev.active_descendant != next.active_descendant
        || prev.locked != next.locked
}

fn nodes_equal(a: &[A11yNode], b: &[A11yNode]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| node_equal(x, y))
}

fn node_equal(a: &A11yNode, b: &A11yNode) -> bool {
    a.id == b.id
        && a.parent == b.parent
        && a.children == b.children
        && a.role == b.role
        && a.name == b.name
        && a.description == b.description
        && values_equal(&a.value, &b.value)
        && a.states == b.states
        && a.actions == b.actions
        && a.relations == b.relations
        && rect_equal(a.bounds, b.bounds)
        && opt_rect_equal(a.clip, b.clip)
        && opt_text_equal(&a.text, &b.text)
        && a.set_info == b.set_info
        && a.table_info == b.table_info
        && a.live == b.live
}

fn rect_equal(a: Rect, b: Rect) -> bool {
    a.x.to_bits() == b.x.to_bits()
        && a.y.to_bits() == b.y.to_bits()
        && a.w.to_bits() == b.w.to_bits()
        && a.h.to_bits() == b.h.to_bits()
}

fn opt_rect_equal(a: Option<Rect>, b: Option<Rect>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => rect_equal(x, y),
        (None, None) => true,
        _ => false,
    }
}

fn opt_text_equal(a: &Option<TextInfo>, b: &Option<TextInfo>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            x.value == y.value
                && x.selection == y.selection
                && x.caret == y.caret
                && x.marked_range == y.marked_range
                && x.attributes == y.attributes
                && x.char_bounds.len() == y.char_bounds.len()
                && x.char_bounds
                    .iter()
                    .zip(&y.char_bounds)
                    .all(|(r1, r2)| rect_equal(*r1, *r2))
        }
        (None, None) => true,
        _ => false,
    }
}

/// `values_equal` compares two values, with each number compared bit for bit.
pub(crate) fn values_equal(a: &Option<A11yValue>, b: &Option<A11yValue>) -> bool {
    match (a, b) {
        (
            Some(A11yValue::Range {
                value: va,
                min: mna,
                max: mxa,
                step: sa,
                text: ta,
            }),
            Some(A11yValue::Range {
                value: vb,
                min: mnb,
                max: mxb,
                step: sb,
                text: tb,
            }),
        ) => {
            va.map(f64::to_bits) == vb.map(f64::to_bits)
                && mna.to_bits() == mnb.to_bits()
                && mxa.to_bits() == mxb.to_bits()
                && sa.to_bits() == sb.to_bits()
                && ta == tb
        }
        _ => a == b,
    }
}
