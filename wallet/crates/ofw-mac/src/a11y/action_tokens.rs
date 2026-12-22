//! This module maps native custom action tokens to stable toolkit action identities per node.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ofw_ui::{A11yNode, A11ySnapshot, NodeId};

/// `CustomActionKind` separates widget custom action ids from bridge actions.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CustomActionKind {
    Widget(String),
    ToggleSelection,
    ScrollTo,
}

impl CustomActionKind {
    /// `offered_by` reports whether `node` still exposes this action.
    pub(crate) fn offered_by(&self, node: &A11yNode) -> bool {
        match self {
            CustomActionKind::Widget(id) => node.actions.custom.iter().any(|item| item.id == *id),
            CustomActionKind::ScrollTo => node.actions.scroll_to,
            CustomActionKind::ToggleSelection => node.actions.press && node.actions.toggle,
        }
    }
}

type ActionKey = (NodeId, CustomActionKind);

/// `ActionTokens` issues one non-zero token per offered node action. It forgets the token once the
/// node stops offering the action, so an action that returns later gets a fresh token and an old
/// `OFWCustomAction` stays inert. Tokens are never reused.
pub(crate) struct ActionTokens {
    by_key: BTreeMap<ActionKey, u64>,
    by_token: BTreeMap<u64, ActionKey>,
    next: u64,
}

impl Default for ActionTokens {
    fn default() -> ActionTokens {
        ActionTokens {
            by_key: BTreeMap::new(),
            by_token: BTreeMap::new(),
            next: 1,
        }
    }
}

impl ActionTokens {
    /// `sync_node` keeps tokens only for `active` on `node_id` and returns one token per entry.
    pub(crate) fn sync_node(&mut self, node_id: NodeId, active: &[CustomActionKind]) -> Vec<u64> {
        let keep: BTreeSet<&CustomActionKind> = active.iter().collect();
        self.forget(|(id, kind)| *id == node_id && !keep.contains(kind));
        active
            .iter()
            .map(|kind| self.token_for((node_id, kind.clone())))
            .collect()
    }

    /// `lookup` resolves a live token to the node and action it was issued for.
    pub(crate) fn lookup(&self, token: u64) -> Option<ActionKey> {
        self.by_token.get(&token).cloned()
    }

    /// `prune` forgets every token whose node vanished, stopped offering the action, or no longer
    /// passes `offers`, the check that gates every custom action list.
    pub(crate) fn prune(&mut self, snapshot: &A11ySnapshot, offers: impl Fn(&A11yNode) -> bool) {
        self.forget(|(id, kind)| {
            !snapshot
                .node(*id)
                .is_some_and(|node| offers(node) && kind.offered_by(node))
        });
    }

    /// `clear` forgets every token while keeping the counter, so no old token is issued again.
    pub(crate) fn clear(&mut self) {
        self.by_key.clear();
        self.by_token.clear();
    }

    fn token_for(&mut self, key: ActionKey) -> u64 {
        if let Some(&token) = self.by_key.get(&key) {
            return token;
        }
        let token = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        self.by_token.insert(token, key.clone());
        self.by_key.insert(key, token);
        token
    }

    fn forget(&mut self, mut stale: impl FnMut(&ActionKey) -> bool) {
        let keys: Vec<ActionKey> = self.by_key.keys().filter(|k| stale(k)).cloned().collect();
        for key in keys {
            if let Some(token) = self.by_key.remove(&key) {
                self.by_token.remove(&token);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ofw_ui::{A11yNode, A11ySnapshot, CustomAction, NodeId, Rect, Role};

    use super::{ActionTokens, CustomActionKind};

    fn snapshot_offering(id: NodeId, action_ids: &[&str]) -> A11ySnapshot {
        let root = NodeId::next();
        let mut win = A11yNode::new(root, Role::Window, "W", Rect::new(0.0, 0.0, 9.0, 9.0));
        win.children = vec![id];
        let mut node = A11yNode::new(id, Role::Button, "B", Rect::new(0.0, 0.0, 9.0, 9.0));
        node.parent = Some(root);
        for &action in action_ids {
            node.actions.custom.push(CustomAction {
                id: action.into(),
                name: action.into(),
            });
        }
        A11ySnapshot {
            revision: 1,
            root,
            nodes: vec![win, node],
            focus: None,
            active_descendant: None,
            events: Vec::new(),
            locked: false,
        }
    }

    #[test]
    fn pruned_action_returns_with_a_fresh_token() {
        let id = NodeId::next();
        let kind = CustomActionKind::Widget("send".into());
        let mut tokens = ActionTokens::default();
        let first = tokens.sync_node(id, std::slice::from_ref(&kind))[0];
        assert_eq!(tokens.lookup(first), Some((id, kind.clone())));
        tokens.prune(&snapshot_offering(id, &[]), |_| true);
        assert_eq!(tokens.lookup(first), None);
        tokens.prune(&snapshot_offering(id, &["send"]), |_| true);
        let second = tokens.sync_node(id, std::slice::from_ref(&kind))[0];
        assert_ne!(first, second);
        assert_eq!(tokens.lookup(first), None);
    }
}
