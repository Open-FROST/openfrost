//! This module builds the accessibility tree for [`super::Menu`] and nested submenus.

use std::collections::BTreeMap;

use super::a11y_nodes::{build_leaf_node, build_submenu_node, entry_key_tag};
use super::actions::{is_selectable_at, MAX_SUBMENU_DEPTH};
use super::Menu;
use crate::access::{A11yBuilder, A11yKey, A11yNode, NodeId, Role, SetInfo, States};
use crate::access_escape::a11y_label;
use crate::event::{MenuEntry, MenuSpec};
use crate::geometry::{Point, Rect};

struct EmitState {
    path: Vec<usize>,
    active_live: Option<NodeId>,
}

struct EntryMeta {
    depth: usize,
    bounds: Rect,
    clip: Option<Rect>,
    set_info: Option<SetInfo>,
}

struct SubmenuEmit<'a> {
    raw_id: NodeId,
    title: &'a str,
    spec: &'a MenuSpec,
}

fn is_sub_enabled(spec: &MenuSpec, depth: usize) -> bool {
    depth + 1 < MAX_SUBMENU_DEPTH && super::actions::first_selectable_at(spec, depth + 1).is_some()
}

impl Menu {
    pub(super) fn build_menu_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.a11y_targets.borrow_mut().clear();
        let panel0 = self.panels.first().map_or(Rect::ZERO, |p| p.rect);
        let bounds = panel0.translate(builder.origin());
        let mut root = A11yNode::new(self.id, Role::Menu, &self.name, bounds);
        if self.modal_popup.get() {
            root.states.insert(States::MODAL);
        }
        if self.focusable_menu() {
            root.states.insert(States::FOCUSABLE);
        }
        root.actions.cancel = self.modal_popup.get() || self.active_path.len() > 1;
        let mut state = EmitState {
            path: Vec::new(),
            active_live: None,
        };
        let base_key = A11yKey::model("ofw-ui:menu-item", self.id.raw());
        let root_live = builder.with_node(root, |b| {
            self.emit_level(b, &base_key, &self.spec, 0, &mut state);
        });
        if let Some(node) = builder.node_mut(root_live) {
            node.relations.active_descendant = state.active_live;
        }
        Some(root_live)
    }

    fn emit_level(
        &self,
        b: &mut A11yBuilder,
        parent_key: &A11yKey,
        spec: &MenuSpec,
        depth: usize,
        state: &mut EmitState,
    ) {
        let total = spec
            .items
            .iter()
            .filter(|e| !matches!(e, MenuEntry::Separator))
            .count();
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut pos = 0_usize;
        for (idx, entry) in spec.items.iter().enumerate() {
            state.path.push(idx);
            let meta = self.entry_meta(b, entry, depth, idx, total, &mut pos);
            let tag = entry_key_tag(entry);
            let count = seen.entry(tag.clone()).or_insert(0);
            let item_key = parent_key.clone().part(tag).part(count.to_string());
            *count += 1;
            self.emit_entry(b, item_key, entry, meta, state);
            let _ = state.path.pop();
        }
    }

    fn entry_meta(
        &self,
        b: &A11yBuilder,
        entry: &MenuEntry,
        depth: usize,
        idx: usize,
        total: usize,
        pos: &mut usize,
    ) -> EntryMeta {
        let panel = self.panels.get(depth);
        let bounds = panel
            .and_then(|p| p.row_rects.get(idx).copied())
            .unwrap_or(Rect::ZERO)
            .translate(b.origin());
        let clip = panel.map(|p| p.rect.translate(b.origin()));
        let is_sep = matches!(entry, MenuEntry::Separator);
        if !is_sep {
            *pos += 1;
        }
        let set_info = (!is_sep && total > 0).then_some(SetInfo {
            position: *pos,
            size: total,
        });
        EntryMeta {
            depth,
            bounds,
            clip,
            set_info,
        }
    }

    fn emit_entry(
        &self,
        b: &mut A11yBuilder,
        item_key: A11yKey,
        entry: &MenuEntry,
        meta: EntryMeta,
        state: &mut EmitState,
    ) {
        let raw_id = b.id_for_key(item_key);
        if let MenuEntry::Submenu { title, spec } = entry {
            let sub = SubmenuEmit {
                raw_id,
                title,
                spec,
            };
            self.emit_submenu(b, sub, meta, state);
            return;
        }
        let mut node = build_leaf_node(raw_id, entry, meta.bounds);
        node.clip = meta.clip;
        node.set_info = meta.set_info;
        let live_id = b.add_leaf(node);
        self.record_target(raw_id, live_id, &state.path);
        if state.path == self.active_path && is_selectable_at(entry, meta.depth) {
            state.active_live = Some(live_id);
        }
    }

    fn emit_submenu(
        &self,
        b: &mut A11yBuilder,
        sub: SubmenuEmit<'_>,
        meta: EntryMeta,
        state: &mut EmitState,
    ) {
        let enabled = is_sub_enabled(sub.spec, meta.depth);
        let expanded = enabled && self.is_expanded_prefix(&state.path);
        let safe = a11y_label(sub.title, "Submenu");
        let mut node = build_submenu_node(
            sub.raw_id,
            &safe,
            meta.bounds,
            meta.set_info,
            enabled,
            expanded,
        );
        node.clip = self.opener_clip(meta.clip, meta.depth, b.origin(), expanded);
        let d = meta.depth + 1;
        let live = b.with_node(node, |b| {
            if expanded {
                self.emit_sub_panel(b, sub.raw_id, &safe, sub.spec, d, state);
            }
        });
        self.record_target(sub.raw_id, live, &state.path);
        if state.path == self.active_path && enabled {
            state.active_live = Some(live);
        }
    }

    fn emit_sub_panel(
        &self,
        b: &mut A11yBuilder,
        opener: NodeId,
        title: &crate::A11yText,
        spec: &MenuSpec,
        depth: usize,
        state: &mut EmitState,
    ) {
        let rect = self
            .panels
            .get(depth)
            .map_or(Rect::ZERO, |p| p.rect)
            .translate(b.origin());
        // Children share the opener's identity without copying its ancestry.
        let panel_key = A11yKey::model("ofw-ui:submenu-panel", opener.raw());
        let sid = b.id_for_key(panel_key.clone());
        let sub_node = A11yNode::new(sid, Role::Menu, title, rect);
        let _ = b.with_node(sub_node, |b| {
            self.emit_level(b, &panel_key, spec, depth, state)
        });
    }

    /// `opener_clip` widens a submenu opener's clip to take in every panel below it, which lie
    /// outside the parent panel, because a hit test skips the subtree of a node whose clip misses
    /// the point. The panels follow the active path, so all panels deeper than an expanded
    /// opener's belong to its subtree.
    fn opener_clip(
        &self,
        clip: Option<Rect>,
        depth: usize,
        origin: Point,
        expanded: bool,
    ) -> Option<Rect> {
        let below = self.panels.get(depth + 1..).filter(|_| expanded);
        let below = below.unwrap_or_default().iter();
        clip.map(|clip| below.fold(clip, |c, p| c.union(p.rect.translate(origin))))
    }

    fn is_expanded_prefix(&self, path: &[usize]) -> bool {
        self.active_path.len() > path.len() && self.active_path.starts_with(path)
    }

    fn record_target(&self, raw_id: NodeId, live_id: NodeId, path: &[usize]) {
        let mut map = self.a11y_targets.borrow_mut();
        map.insert(raw_id, path.to_vec());
        map.insert(live_id, path.to_vec());
    }
}
