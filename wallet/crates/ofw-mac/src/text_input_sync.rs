//! This module holds internal [`ImeState`] synchronization, epoch, truncation and edit helpers.

use ofw_ui::{wipe_string, A11yNode, A11ySnapshot, Event, NodeId, States};

use crate::effects::is_secure_focus;
use crate::events::clean_typed_text;
use crate::text_input::{
    utf16_offset_to_scalar, DiscardedComposition, ImeState, Utf16Range, NS_NOT_FOUND,
};
use crate::text_input_query::clamp_replacement_range_with_widths;
use crate::wipe::wipe_opt_string;

impl ImeState {
    pub(crate) fn mark_handled(&mut self) {
        self.handled_by_ime = true;
    }

    pub(crate) fn abort_key_down(&mut self) {
        if !self.in_key_down {
            wipe_opt_string(&mut self.pending_insert);
            return;
        }
        if !self.key_down_aborted {
            self.advance_epoch();
        }
        self.key_down_aborted = true;
        self.handled_by_ime = true;
        wipe_opt_string(&mut self.pending_insert);
    }

    /// `abort_on_blur` invalidates any active key press or buffered plain text when the window
    /// resigns key status, deactivates or closes.
    pub fn abort_on_blur(&mut self) {
        self.advance_epoch();
        if self.in_key_down {
            self.abort_key_down();
        } else {
            wipe_opt_string(&mut self.pending_insert);
        }
    }

    pub(crate) fn advance_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// `clear_after_panic` wipes the composition and pending text, advances the epoch and returns
    /// the previous composition owner so recovery can cancel any widget preedit.
    pub fn clear_after_panic(&mut self) -> Option<NodeId> {
        self.advance_epoch();
        self.plain_widths.clear();
        let committing = self.committing_owner.take();
        let owner = self.take_composition().and_then(|d| d.owner).or(committing);
        if self.in_key_down {
            self.abort_key_down();
        } else {
            self.reset_key_down();
        }
        owner
    }

    pub(crate) fn clear_committing_owner(&mut self) {
        self.committing_owner = None;
    }

    pub(crate) fn sync_same_node_marked(
        &mut self,
        snapshot: &A11ySnapshot,
    ) -> Option<DiscardedComposition> {
        self.marked.as_ref()?;
        let owner = self.composing_node?;
        let info = snapshot.node(owner)?.text.as_ref()?;
        let pub_len = info
            .marked_range
            .filter(|&(s, e)| s < e)
            .map(|(s, e)| e - s);
        if let Some(len) = pub_len {
            self.saw_published_marked = true;
            self.truncate_marked_to_scalars(len);
            return None;
        }
        if self.saw_published_marked {
            let _ = self.take_composition();
            return Some(DiscardedComposition { owner: None });
        }
        None
    }

    pub(crate) fn reconcile_post_preedit(&mut self, snapshot: &A11ySnapshot) -> bool {
        let Some(owner) = self.composing_node else {
            // Marked text stored with no focused widget has no owner that could accept it.
            return self.marked.is_some() && self.clear_composition();
        };
        if self.marked.is_none() || snapshot.focus != Some(owner) {
            return false;
        }
        let Some(node) = snapshot.node(owner) else {
            return self.clear_composition();
        };
        let pub_len = node
            .text
            .as_ref()
            .and_then(|info| info.marked_range)
            .filter(|&(s, e)| s < e)
            .map(|(s, e)| e - s);
        if let Some(len) = pub_len {
            self.saw_published_marked = true;
            self.truncate_marked_to_scalars(len);
            false
        } else if rejects_preedit(node) {
            self.clear_composition()
        } else {
            false
        }
    }

    fn truncate_marked_to_scalars(&mut self, max_scalars: usize) {
        let Some(ref mut current) = self.marked else {
            return;
        };
        let Some((byte_idx, _)) = current.char_indices().nth(max_scalars) else {
            return;
        };
        let mut trimmed = current[..byte_idx].to_string();
        std::mem::swap(current, &mut trimmed);
        wipe_string(&mut trimmed);
    }

    pub(crate) fn is_key_down_aborted(&self) -> bool {
        self.key_down_aborted
    }

    pub(crate) fn key_down_origin_or(&self, fallback: Option<NodeId>) -> Option<NodeId> {
        if self.in_key_down {
            self.key_down_origin
        } else {
            fallback
        }
    }

    pub(crate) fn step_origin(&mut self, snapshot: &A11ySnapshot) -> Option<Option<NodeId>> {
        if is_secure_focus(snapshot) {
            self.abort_key_down();
            self.handled_by_ime = true;
            return None;
        }
        if self.in_key_down {
            if self.key_down_aborted || snapshot.focus != self.key_down_origin {
                self.abort_key_down();
                return None;
            }
            Some(self.key_down_origin)
        } else {
            Some(snapshot.focus)
        }
    }

    pub(crate) fn blocks_callback(&mut self, snapshot: &A11ySnapshot) -> bool {
        let discarded = self.sync_snapshot(snapshot).is_some();
        let secure = is_secure_focus(snapshot);
        let aborted =
            self.in_key_down && (self.key_down_aborted || snapshot.focus != self.key_down_origin);
        if discarded || secure || aborted {
            self.abort_key_down();
            self.handled_by_ime = true;
            return true;
        }
        false
    }

    pub(crate) fn should_flush_on_insert(&self, replacement: Utf16Range) -> bool {
        replacement.location != NS_NOT_FOUND || self.marked.is_some()
    }

    pub(crate) fn store_marked(
        &mut self,
        text: &str,
        sel_loc: usize,
        focus: Option<NodeId>,
    ) -> usize {
        self.advance_epoch();
        wipe_opt_string(&mut self.marked);
        self.saw_published_marked = false;
        if text.is_empty() {
            self.committing_owner = self.composing_node.take();
            0
        } else {
            self.committing_owner = None;
            self.marked = Some(text.to_string());
            self.composing_node = focus;
            utf16_offset_to_scalar(text, sel_loc)
        }
    }

    pub(crate) fn commit_marked(&mut self, text: String) -> Vec<Event> {
        self.advance_epoch();
        let mut out = Vec::new();
        self.flush_pending_insert(&mut out);
        self.committing_owner = self.composing_node.take();
        self.saw_published_marked = false;
        self.handled_by_ime = true;
        out.push(Event::ImeCommit(text));
        out
    }

    pub(crate) fn insert_replacement(
        &mut self,
        snapshot: &A11ySnapshot,
        mut text: String,
        replacement: Utf16Range,
    ) -> Vec<Event> {
        let mut out = Vec::new();
        self.flush_pending_insert(&mut out);
        let rep = clamp_replacement_range_with_widths(
            snapshot,
            &self.plain_widths,
            self.marked.as_deref(),
            replacement,
        );
        self.advance_epoch();
        wipe_opt_string(&mut self.marked);
        let prev_owner = self.composing_node.take();
        self.saw_published_marked = false;
        self.handled_by_ime = true;
        if let Some(range) = rep {
            self.committing_owner = prev_owner;
            self.plain_widths
                .record_insert(snapshot, Some(range), &text);
            out.push(Event::ImeReplace { range, text });
        } else {
            self.committing_owner = None;
            wipe_string(&mut text);
        }
        out
    }

    pub(crate) fn buffer_pending_insert(&mut self, mut text: String) {
        match &mut self.pending_insert {
            Some(existing) => {
                // A new buffer holds both parts, so growing never frees the old text unwiped.
                let mut joined = String::with_capacity(existing.len() + text.len());
                joined.push_str(existing);
                joined.push_str(&text);
                wipe_string(existing);
                wipe_string(&mut text);
                *existing = joined;
            }
            None => self.pending_insert = Some(text),
        }
    }

    pub(crate) fn flush_pending_insert(&mut self, out: &mut Vec<Event>) {
        if let Some(ev) = self.take_pending_text() {
            out.push(ev);
        }
    }

    pub(crate) fn take_pending_text(&mut self) -> Option<Event> {
        let mut pending = self.pending_insert.take()?;
        let cleaned = clean_typed_text(&pending);
        wipe_string(&mut pending);
        cleaned.map(Event::Text)
    }
}

/// `rejects_preedit` reports whether `node`, which published no marked range, shows that it
/// cannot take a preedit. An editable field without `TextInfo` may still take one.
fn rejects_preedit(node: &A11yNode) -> bool {
    node.actions.set_text
        || !node.states.contains(States::EDITABLE)
        || node.states.contains(States::READ_ONLY)
        || node.states.contains(States::DISABLED)
}

pub(crate) fn plain_key_events(
    key_event: Option<Event>,
    mut inserted: Option<String>,
) -> Vec<Event> {
    let shortcut = matches!(
        key_event,
        Some(Event::Key { mods, .. }) if mods.cmd || mods.ctrl
    );
    let mut events = Vec::new();
    if let Some(ev) = key_event {
        events.push(ev);
    }
    if !shortcut {
        if let Some(text) = inserted.as_deref().and_then(clean_typed_text) {
            events.push(Event::Text(text));
        }
    }
    wipe_opt_string(&mut inserted);
    events
}
