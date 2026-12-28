//! This module plans `AXValueChanged` posts only for nodes whose exposed value changed between two
//! syncs, whether a toolkit event named the change or not.

#![forbid(unsafe_code)]

use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, NodeId, Role};

use super::{PlannedPost, PostTarget, PrevA11yState};
use crate::a11y::tree::EffectiveTree;
use crate::a11y::value::{
    extract_exposed_value, live_visible, push_mapped_event, push_node, range_limits,
    value_description, ExposedValue, AX_VALUE_CHANGED,
};

/// `ValueKey` holds everything a node's value exposes, for exact notification diffing: the
/// normalized `accessibilityValue`, `accessibilityValueDescription`, the range limits and the
/// `TextInfo` text the string-for-range getters read, which an explicit value can hide.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ValueKey {
    value: Option<ExposedKey>,
    description: Option<String>,
    limits: [Option<u64>; 2],
    text: Option<String>,
}

/// `ExposedKey` compares two [`ExposedValue`]s exactly, a float by its bits.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ExposedKey {
    Text(String),
    I64(i64),
    Int(i32),
    F64Bits(u64),
}

/// `value_key` keys what `node` exposes as its value, or gives `None` when it exposes nothing.
pub(super) fn value_key(node: &A11yNode) -> Option<ValueKey> {
    if node.role == Role::SecureTextField {
        return None;
    }
    let key = ValueKey {
        value: extract_exposed_value(node).map(|value| match value {
            ExposedValue::Text(s) => ExposedKey::Text(s),
            ExposedValue::I64(n) => ExposedKey::I64(n),
            ExposedValue::Int(n) => ExposedKey::Int(n),
            ExposedValue::F64(f) => ExposedKey::F64Bits(f.to_bits()),
        }),
        description: value_description(node).map(|text| ofw_ui::spoken_text(text).into_owned()),
        limits: range_limits(node).map(|limit| limit.map(f64::to_bits)),
        text: node
            .text
            .as_ref()
            .map(|info| ofw_ui::display_safe(&info.value, usize::MAX)),
    };
    (key != ValueKey::default()).then_some(key)
}

impl PrevA11yState {
    /// `push_mapped_diffed` plans `ev`'s mapped notifications, posting a node's `AXValueChanged`
    /// only when its exposed value differs from the previous sync, as `ValueChanged` does.
    pub(super) fn push_mapped_diffed(
        &self,
        ev: &A11yEvent,
        snapshot: &A11ySnapshot,
        tree: &EffectiveTree,
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        let mut mapped = Vec::new();
        push_mapped_event(ev, snapshot, tree, &mut mapped);
        for post in mapped {
            match post.target {
                PostTarget::Node(id) if post.name == AX_VALUE_CHANGED => {
                    self.push_value_change(id, snapshot, tree, next, posts);
                }
                _ => posts.push(post),
            }
        }
    }

    /// `push_value_diffs` posts the value changes no toolkit event named, such as a node gaining
    /// or losing its text. Event-driven posts of the same change merge in `dedup_posts`.
    pub(super) fn push_value_diffs(
        &self,
        snapshot: &A11ySnapshot,
        tree: &EffectiveTree,
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        for (&id, value) in &next.values {
            if self.values.get(&id).is_some_and(|old| old != value) {
                self.push_value_change(id, snapshot, tree, next, posts);
            }
        }
    }

    pub(super) fn push_value_change(
        &self,
        id: NodeId,
        snapshot: &A11ySnapshot,
        tree: &EffectiveTree,
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        if !tree.contains(id) {
            return;
        }
        let Some(node) = live_visible(snapshot, id) else {
            return;
        };
        if node.role == Role::SecureTextField {
            return;
        }
        // A node new to the exposed tree has no previous value; its layout notice covers it. With
        // no baseline, a queued change posts even when it removed the value. A column header
        // exposes only a description and limits, not its sort direction, which posts as layout;
        // with no baseline its queued change is most likely a sort, so it waits for one.
        let (old, new) = (self.values.get(&id), next.values.get(&id));
        let first = !self.initialized && node.role != Role::ColumnHeader;
        let changed = first || matches!((old, new), (Some(o), Some(n)) if o != n);
        if changed {
            push_node(id, snapshot.root, AX_VALUE_CHANGED, posts);
        }
    }
}
