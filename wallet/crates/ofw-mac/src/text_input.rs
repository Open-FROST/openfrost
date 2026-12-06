//! This module holds platform-free `NSTextInputClient` state and UTF-16 range conversions.
//! Custom macOS key bindings have no effect because `doCommandBySelector:` routes commands by key.

use std::fmt;

use ofw_ui::{A11ySnapshot, Event, NodeId};

use crate::events::clean_typed_text;
pub use crate::text_input_drive::{
    drive_batch, drive_finish_key_down, drive_insert_text, drive_set_marked_text,
    drive_unmark_text, EventBatch, TextInputHost,
};
use crate::text_input_query::clamp_replacement_range;
pub use crate::text_input_query::{
    character_index_from_snapshot, first_rect_from_snapshot, marked_range_from_snapshot,
    selected_range_from_snapshot, substring_from_snapshot,
};
pub use crate::text_input_utf16::{
    scalar_offset_to_utf16, scalar_range_to_utf16, slice_utf16_range, utf16_offset_to_scalar,
    Utf16Range, NS_NOT_FOUND,
};

struct Redacted;

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("..")
    }
}

/// `ImeState` tracks active `NSTextInputClient` composition and keystroke dispatch state.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ImeState {
    marked: Option<String>,
    composing_node: Option<NodeId>,
    in_key_down: bool,
    had_marked_before_key: bool,
    handled_by_ime: bool,
    saw_command: bool,
    pending_insert: Option<String>,
}

impl fmt::Debug for ImeState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let marked = self.marked.as_ref().map(|_| Redacted);
        let pending = self.pending_insert.as_ref().map(|_| Redacted);
        f.debug_struct("ImeState")
            .field("marked", &marked)
            .field("in_key_down", &self.in_key_down)
            .field("pending_insert", &pending)
            .finish_non_exhaustive()
    }
}

impl ImeState {
    /// `new` creates an idle input method state with no marked text.
    pub fn new() -> ImeState {
        ImeState::default()
    }

    /// `has_marked_text` reports whether an input method composition is active.
    pub fn has_marked_text(&self) -> bool {
        self.marked.is_some()
    }

    /// `reset_key_down` clears per-keystroke tracking at the start of every `keyDown:`.
    pub fn reset_key_down(&mut self) {
        self.in_key_down = false;
        self.had_marked_before_key = false;
        self.handled_by_ime = false;
        self.saw_command = false;
        self.pending_insert = None;
    }

    /// `clear_composition` drops any active or pending composition text without emitting an event.
    pub fn clear_composition(&mut self) -> bool {
        let had = self.marked.take().is_some();
        self.composing_node = None;
        self.reset_key_down();
        had
    }

    /// `sync_focus` drops any active composition when focus moves away from its owning node.
    pub fn sync_focus(&mut self, current_focus: Option<NodeId>) -> bool {
        if self.marked.is_some() && self.composing_node != current_focus {
            let _ = self.clear_composition();
            true
        } else {
            false
        }
    }

    /// `begin_key_down` prepares per-keystroke tracking before `interpretKeyEvents:`.
    pub fn begin_key_down(&mut self) {
        let had_marked = self.marked.is_some();
        self.reset_key_down();
        self.in_key_down = true;
        self.had_marked_before_key = had_marked;
    }

    /// `set_marked_text` updates active composition text and returns ordered toolkit events.
    pub fn set_marked_text(
        &mut self,
        snapshot: &A11ySnapshot,
        text: String,
        selected: Utf16Range,
        replacement: Utf16Range,
    ) -> Vec<Event> {
        let _ = self.sync_focus(snapshot.focus);
        let mut out = Vec::new();
        self.flush_pending_insert(&mut out);
        self.handled_by_ime = true;
        if let Some(range) = clamp_replacement_range(snapshot, replacement) {
            out.push(Event::ImeReplace {
                range,
                text: String::new(),
            });
        }
        let caret = self.store_marked(&text, selected.location, snapshot.focus);
        out.push(Event::ImePreedit { text, caret });
        out
    }

    fn store_marked(&mut self, text: &str, sel_loc: usize, focus: Option<NodeId>) -> usize {
        if text.is_empty() {
            self.marked = None;
            self.composing_node = None;
            0
        } else {
            self.marked = Some(text.to_string());
            self.composing_node = focus;
            utf16_offset_to_scalar(text, sel_loc)
        }
    }

    /// `unmark_text` commits active marked text when present.
    pub fn unmark_text(&mut self, snapshot: &A11ySnapshot) -> Vec<Event> {
        let _ = self.sync_focus(snapshot.focus);
        let mut out = Vec::new();
        self.flush_pending_insert(&mut out);
        if let Some(marked) = self.marked.take() {
            self.composing_node = None;
            self.handled_by_ime = true;
            out.push(Event::ImeCommit(marked));
        }
        out
    }

    /// `do_command` notes that AppKit dispatched a command selector during `interpretKeyEvents:`.
    pub fn do_command(&mut self) {
        self.saw_command = true;
    }

    /// `insert_text` handles replacement ranges, composition commits and plain typed text.
    pub fn insert_text(
        &mut self,
        snapshot: &A11ySnapshot,
        text: String,
        replacement: Utf16Range,
    ) -> Vec<Event> {
        let _ = self.sync_focus(snapshot.focus);
        if replacement.location != NS_NOT_FOUND {
            return self.insert_replacement(snapshot, text, replacement);
        }
        if self.marked.take().is_some() {
            let mut out = Vec::new();
            self.flush_pending_insert(&mut out);
            self.composing_node = None;
            self.handled_by_ime = true;
            out.push(Event::ImeCommit(text));
            return out;
        }
        if self.in_key_down && !self.handled_by_ime && !self.had_marked_before_key {
            self.buffer_pending_insert(text);
            return Vec::new();
        }
        clean_typed_text(&text)
            .map(Event::Text)
            .into_iter()
            .collect()
    }

    /// `finish_key_down` returns any buffered plain key and text events for one `keyDown:`.
    pub fn finish_key_down(&mut self, key_event: Option<Event>) -> Vec<Event> {
        self.in_key_down = false;
        let inserted = self.pending_insert.take();
        if self.handled_by_ime || self.marked.is_some() {
            return Vec::new();
        }
        if self.had_marked_before_key && !self.saw_command {
            return Vec::new();
        }
        plain_key_events(key_event, inserted)
    }

    fn insert_replacement(
        &mut self,
        snapshot: &A11ySnapshot,
        text: String,
        replacement: Utf16Range,
    ) -> Vec<Event> {
        let mut out = Vec::new();
        self.flush_pending_insert(&mut out);
        self.marked = None;
        self.composing_node = None;
        self.handled_by_ime = true;
        if let Some(range) = clamp_replacement_range(snapshot, replacement) {
            out.push(Event::ImeReplace { range, text });
        }
        out
    }

    fn buffer_pending_insert(&mut self, text: String) {
        match &mut self.pending_insert {
            Some(existing) => existing.push_str(&text),
            None => self.pending_insert = Some(text),
        }
    }

    fn flush_pending_insert(&mut self, out: &mut Vec<Event>) {
        if let Some(pending) = self.pending_insert.take() {
            if let Some(clean) = clean_typed_text(&pending) {
                out.push(Event::Text(clean));
            }
        }
    }
}

fn plain_key_events(key_event: Option<Event>, inserted: Option<String>) -> Vec<Event> {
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
    events
}
