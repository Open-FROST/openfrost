//! This module builds one effective accessible hierarchy and modal scope from an [`A11ySnapshot`].

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ofw_ui::{A11yNode, A11ySnapshot, NodeId, Point, Role, States};

/// `modal_scope` returns the ids inside the active modal (last `MODAL` node plus its physical and
/// owned descendants), or `None` when no modal is open.
pub(crate) fn modal_scope(snapshot: &A11ySnapshot) -> Option<BTreeSet<NodeId>> {
    let modal = snapshot
        .nodes
        .iter()
        .rev()
        .find(|n| n.states.contains(States::MODAL))?;
    let index: BTreeMap<NodeId, &A11yNode> = snapshot.nodes.iter().map(|n| (n.id, n)).collect();
    let mut scope = BTreeSet::new();
    let mut stack = vec![modal.id];
    while let Some(id) = stack.pop() {
        if !scope.insert(id) {
            continue;
        }
        if let Some(node) = index.get(&id) {
            stack.extend(node.children.iter().copied());
            stack.extend(node.relations.owns.iter().copied());
        }
    }
    Some(scope)
}

/// `in_modal_scope` reports whether `id` lies inside the active modal scope (or no modal is open).
pub(crate) fn in_modal_scope(snapshot: &A11ySnapshot, id: NodeId) -> bool {
    modal_scope(snapshot).is_none_or(|scope| scope.contains(&id))
}

/// `effective_focus` returns the live, accessible non-root focused element or active descendant.
pub(crate) fn effective_focus(snapshot: &A11ySnapshot) -> Option<NodeId> {
    if snapshot.locked {
        return None;
    }
    let id = snapshot.active_descendant.or(snapshot.focus)?;
    if id == snapshot.root {
        return None;
    }
    let node = snapshot.node(id)?;
    (!node.states.contains(States::INACCESSIBLE)).then_some(id)
}

/// `EffectiveTree` holds reciprocal parent/child edges incorporating `INACCESSIBLE` pruning and
/// `relations.owns` reparenting with unique parenthood and cycle prevention.
pub(crate) struct EffectiveTree {
    root: NodeId,
    parent: BTreeMap<NodeId, Option<NodeId>>,
    children: BTreeMap<NodeId, Vec<NodeId>>,
}

impl EffectiveTree {
    /// `build` constructs the effective accessible hierarchy for `snapshot`.
    pub(crate) fn build(snapshot: &A11ySnapshot) -> EffectiveTree {
        let mut tree = EffectiveTree {
            root: snapshot.root,
            parent: BTreeMap::new(),
            children: BTreeMap::new(),
        };
        if snapshot.locked {
            return tree;
        }
        let index: BTreeMap<NodeId, &A11yNode> = snapshot.nodes.iter().map(|n| (n.id, n)).collect();
        let Some(root_node) = index.get(&snapshot.root) else {
            return tree;
        };
        if root_node.states.contains(States::INACCESSIBLE) {
            return tree;
        }
        let mut visited = BTreeSet::new();
        visited.insert(snapshot.root);
        let mut order = VecDeque::new();
        order.push_back(snapshot.root);
        tree.attach_physical(&index, snapshot.root, &mut visited, &mut order);
        tree.attach_owned(&index, &mut visited, &mut order);
        tree
    }

    pub(crate) fn root_children(&self) -> &[NodeId] {
        self.children_of(self.root)
    }

    pub(crate) fn children_of(&self, id: NodeId) -> &[NodeId] {
        self.children.get(&id).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.parent.get(&id).copied().flatten()
    }

    pub(crate) fn visible_ids(&self) -> BTreeSet<NodeId> {
        self.parent.keys().copied().collect()
    }

    fn attach_physical(
        &mut self,
        index: &BTreeMap<NodeId, &A11yNode>,
        pid: NodeId,
        visited: &mut BTreeSet<NodeId>,
        order: &mut VecDeque<NodeId>,
    ) {
        let Some(pnode) = index.get(&pid) else {
            return;
        };
        for &cid in &pnode.children {
            let ok = index
                .get(&cid)
                .is_some_and(|c| !c.states.contains(States::INACCESSIBLE));
            if ok && visited.insert(cid) {
                self.link(pid, cid);
                order.push_back(cid);
                self.attach_physical(index, cid, visited, order);
            }
        }
    }

    fn attach_owned(
        &mut self,
        index: &BTreeMap<NodeId, &A11yNode>,
        visited: &mut BTreeSet<NodeId>,
        order: &mut VecDeque<NodeId>,
    ) {
        while let Some(owner_id) = order.pop_front() {
            let Some(owner) = index.get(&owner_id) else {
                continue;
            };
            for &owned_id in &owner.relations.owns {
                let ok = owned_id != self.root
                    && !visited.contains(&owned_id)
                    && index
                        .get(&owned_id)
                        .is_some_and(|n| !n.states.contains(States::INACCESSIBLE))
                    && !self.is_ancestor(owned_id, owner_id);
                if ok && visited.insert(owned_id) {
                    self.link(owner_id, owned_id);
                    order.push_back(owned_id);
                    self.attach_physical(index, owned_id, visited, order);
                }
            }
        }
    }

    fn link(&mut self, pid: NodeId, cid: NodeId) {
        let eff_parent = (pid != self.root).then_some(pid);
        self.parent.insert(cid, eff_parent);
        self.children.entry(pid).or_default().push(cid);
    }

    fn is_ancestor(&self, ancestor: NodeId, mut cur: NodeId) -> bool {
        let mut steps = 0;
        while steps <= self.parent.len() {
            if cur == ancestor {
                return true;
            }
            let Some(next) = self.parent_of(cur) else {
                return false;
            };
            cur = next;
            steps += 1;
        }
        false
    }
}

/// `is_data_row_in_table` reports whether `child` is a real data row inside `parent`.
pub(crate) fn is_data_row_in_table(
    snapshot: &A11ySnapshot,
    parent: &A11yNode,
    child: &A11yNode,
) -> bool {
    if child.states.contains(States::INACCESSIBLE) {
        return false;
    }
    if parent.role == Role::List {
        return matches!(child.role, Role::ListItem | Role::Row)
            && !is_header_row_node(snapshot, child);
    }
    if parent.role == Role::Table && parent.table_info.is_some_and(|t| t.rows == 0) {
        return false;
    }
    if child.role != Role::Row || is_header_row_node(snapshot, child) {
        return false;
    }
    child.table_info.and_then(|t| t.row).is_some()
        || child.children.iter().any(|&cid| {
            snapshot
                .node(cid)
                .is_some_and(|c| matches!(c.role, Role::Cell | Role::RowHeader))
        })
}

pub(crate) fn is_header_row_node(snapshot: &A11ySnapshot, node: &A11yNode) -> bool {
    node.role == Role::Row
        && !node.children.is_empty()
        && node.children.iter().all(|&cid| {
            snapshot
                .node(cid)
                .is_some_and(|c| c.role == Role::ColumnHeader)
        })
}

#[derive(Clone, Copy)]
struct HitCandidate {
    id: NodeId,
    depth: usize,
    area: f64,
}

/// `hit_in_tree` finds the deepest smallest-area accessible non-root node containing `at`.
pub(crate) fn hit_in_tree(snapshot: &A11ySnapshot, at: Point) -> Option<NodeId> {
    if snapshot.locked || !at.is_finite() {
        return None;
    }
    let root = snapshot.node(snapshot.root)?;
    if root.states.contains(States::INACCESSIBLE)
        || root.clip.is_some_and(|clip| !clip.contains(at))
    {
        return None;
    }
    let index: BTreeMap<NodeId, &A11yNode> = snapshot.nodes.iter().map(|n| (n.id, n)).collect();
    let tree = EffectiveTree::build(snapshot);
    let mut best = None;
    for &child in tree.root_children() {
        visit_hit(&tree, &index, child, 1, at, &mut best);
    }
    best.map(|cand| cand.id)
}

fn visit_hit(
    tree: &EffectiveTree,
    index: &BTreeMap<NodeId, &A11yNode>,
    id: NodeId,
    depth: usize,
    at: Point,
    best: &mut Option<HitCandidate>,
) {
    let Some(node) = index.get(&id) else {
        return;
    };
    if node.states.contains(States::INACCESSIBLE)
        || node.clip.is_some_and(|clip| !clip.contains(at))
    {
        return;
    }
    if node.bounds.contains(at) {
        let area = f64::from(node.bounds.w) * f64::from(node.bounds.h);
        let cand = HitCandidate { id, depth, area };
        if is_better_hit(cand, *best) {
            *best = Some(cand);
        }
    }
    for &child in tree.children_of(id) {
        visit_hit(tree, index, child, depth.saturating_add(1), at, best);
    }
}

fn is_better_hit(cand: HitCandidate, best: Option<HitCandidate>) -> bool {
    let Some(prev) = best else {
        return true;
    };
    if cand.depth != prev.depth {
        cand.depth > prev.depth
    } else {
        cand.area <= prev.area
    }
}
