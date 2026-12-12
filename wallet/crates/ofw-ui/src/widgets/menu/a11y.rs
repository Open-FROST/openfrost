//! This module builds the accessibility tree for [`super::Menu`] and nested submenus.

use super::a11y_nodes::{build_leaf_node, build_submenu_node, format_path, safe_title};
use super::actions::{first_selectable, is_selectable, MAX_SUBMENU_DEPTH};
use super::Menu;
use crate::access::{A11yBuilder, A11yKey, A11yNode, NodeId, Role, SetInfo, States};
use crate::event::{MenuEntry, MenuSpec};
use crate::geometry::Rect;

struct EmitState {
    path: Vec<usize>,
    active_live: Option<NodeId>,
}

struct EntryMeta {
    depth: usize,
    bounds: Rect,
    set_info: Option<SetInfo>,
}

struct SubmenuEmit<'a> {
    raw_id: NodeId,
    key_part: &'a str,
    title: &'a str,
    spec: &'a MenuSpec,
}

impl Menu {
    pub(super) fn build_menu_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.a11y_targets.borrow_mut().clear();
        let panel0 = self.panels.first().map_or(Rect::ZERO, |p| p.rect);
        let bounds = panel0.translate(builder.origin());
        let mut root = A11yNode::new(self.id, Role::Menu, &self.name, bounds);
        if self.has_selectable() {
            root.states.insert(States::FOCUSABLE);
        }
        root.actions.cancel = true;
        let mut state = EmitState {
            path: Vec::new(),
            active_live: None,
        };
        let root_live = builder.with_node(root, |b| {
            self.emit_level(b, &self.spec, 0, &mut state);
        });
        if let Some(node) = builder.node_mut(root_live) {
            node.relations.active_descendant = state.active_live;
        }
        Some(root_live)
    }

    fn emit_level(
        &self,
        b: &mut A11yBuilder,
        spec: &MenuSpec,
        depth: usize,
        state: &mut EmitState,
    ) {
        let total = spec
            .items
            .iter()
            .filter(|e| !matches!(e, MenuEntry::Separator))
            .count();
        let mut pos = 0_usize;
        for (idx, entry) in spec.items.iter().enumerate() {
            state.path.push(idx);
            let meta = self.entry_meta(b, entry, depth, idx, total, &mut pos);
            self.emit_entry(b, entry, meta, state);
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
        let bounds = self
            .panels
            .get(depth)
            .and_then(|p| p.row_rects.get(idx).copied())
            .unwrap_or(Rect::ZERO)
            .translate(b.origin());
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
            set_info,
        }
    }

    fn emit_entry(
        &self,
        b: &mut A11yBuilder,
        entry: &MenuEntry,
        meta: EntryMeta,
        state: &mut EmitState,
    ) {
        let key_part = format_path(&state.path);
        let key = A11yKey::model("ofw-ui:menu-item", self.id.raw()).part(&key_part);
        let raw_id = b.id_for_key(key);
        if let MenuEntry::Submenu { title, spec } = entry {
            let sub = SubmenuEmit {
                raw_id,
                key_part: &key_part,
                title,
                spec,
            };
            self.emit_submenu(b, sub, meta, state);
            return;
        }
        let mut node = build_leaf_node(raw_id, entry, meta.bounds);
        node.set_info = meta.set_info;
        let live_id = b.add_leaf(node);
        self.record_target(raw_id, live_id, &state.path);
        if state.path == self.active_path && is_selectable(entry) {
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
        let enabled = first_selectable(sub.spec).is_some();
        let expanded = self.active_path.len() > state.path.len()
            && self.active_path.starts_with(&state.path)
            && meta.depth + 1 < MAX_SUBMENU_DEPTH;
        let safe = safe_title(sub.title, "Submenu");
        let node = build_submenu_node(
            sub.raw_id,
            &safe,
            meta.bounds,
            meta.set_info,
            enabled,
            expanded,
        );
        let live_id = b.with_node(node, |b| {
            if expanded {
                self.emit_sub_panel(b, sub.key_part, &safe, sub.spec, meta.depth + 1, state);
            }
        });
        self.record_target(sub.raw_id, live_id, &state.path);
        if state.path == self.active_path && enabled {
            state.active_live = Some(live_id);
        }
    }

    fn emit_sub_panel(
        &self,
        b: &mut A11yBuilder,
        key_part: &str,
        title: &str,
        spec: &MenuSpec,
        depth: usize,
        state: &mut EmitState,
    ) {
        let rect = self
            .panels
            .get(depth)
            .map_or(Rect::ZERO, |p| p.rect)
            .translate(b.origin());
        let sid = b.id_for_key(A11yKey::model("ofw-ui:menu-sub", self.id.raw()).part(key_part));
        let sub_node = A11yNode::new(sid, Role::Menu, title, rect);
        let _ = b.with_node(sub_node, |b| self.emit_level(b, spec, depth, state));
    }

    fn record_target(&self, raw_id: NodeId, live_id: NodeId, path: &[usize]) {
        let mut map = self.a11y_targets.borrow_mut();
        map.insert(raw_id, path.to_vec());
        map.insert(live_id, path.to_vec());
    }
}
