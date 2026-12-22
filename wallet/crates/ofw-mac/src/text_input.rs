//! This module holds platform-free `NSTextInputClient` state and UTF-16 range conversions.
//! Custom macOS key bindings have no effect because `doCommandBySelector:` routes commands by key.

use std::fmt;

use ofw_ui::{wipe_string, A11ySnapshot, Event, NodeId};

use crate::effects::is_secure_focus;
use crate::events::clean_typed_text;
pub use crate::text_input_batch::{
    drive_batch, drive_ime_batch, sync_focus_state, EventBatch, ImeDriverHost, TextInputHost,
};
pub use crate::text_input_drive::{
    drive_ime_begin_key_down, drive_ime_discard, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_sync_focus,
    drive_ime_unmark_text,
};
pub use crate::text_input_key_down::drive_ime_key_down;
pub use crate::text_input_pair::{
    drive_begin_key_down, drive_discard_composition, drive_finish_key_down, drive_insert_text,
    drive_menu_bar_command, drive_set_marked_text, drive_sync_focus, drive_unmark_text,
};
pub use crate::text_input_query::{
    character_index_from_snapshot, first_rect_from_snapshot, marked_range_from_snapshot,
    selected_range_from_snapshot, substring_from_snapshot, with_substring,
};
use crate::text_input_query::{clamp_replacement_range_with_widths, focused_node};
use crate::text_input_sync::plain_key_events;
pub use crate::text_input_utf16::{
    scalar_offset_to_utf16, scalar_range_to_utf16, slice_utf16_range, utf16_offset_to_scalar,
    utf16_range_to_scalars, Utf16Range, NS_NOT_FOUND,
};
use crate::text_input_widths::PlainUtf16Widths;
use crate::wipe::{wipe_opt_string, WipeOptEvent};

struct Redacted;

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("..")
    }
}

/// `DiscardedComposition` records the node whose composition was just abandoned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscardedComposition {
    /// This optional identifier names the node that owned the discarded composition.
    pub owner: Option<NodeId>,
}

/// `ImeState` tracks active `NSTextInputClient` composition and keystroke dispatch state.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ImeState {
    pub(crate) marked: Option<String>,
    pub(crate) composing_node: Option<NodeId>,
    pub(crate) committing_owner: Option<NodeId>,
    pub(crate) saw_published_marked: bool,
    pub(crate) in_key_down: bool,
    pub(crate) key_down_origin: Option<NodeId>,
    pub(crate) key_down_aborted: bool,
    pub(crate) had_marked_before_key: bool,
    pub(crate) handled_by_ime: bool,
    pub(crate) saw_command: bool,
    pub(crate) pending_insert: Option<String>,
    pub(crate) plain_widths: PlainUtf16Widths,
    pub(crate) epoch: u64,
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

impl Drop for ImeState {
    fn drop(&mut self) {
        wipe_opt_string(&mut self.marked);
        wipe_opt_string(&mut self.pending_insert);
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

    /// `marked_text` borrows the active marked composition string, when present.
    pub fn marked_text(&self) -> Option<&str> {
        self.marked.as_deref()
    }

    /// `reset_key_down` clears per-keystroke tracking and wipes any buffered pending text.
    pub fn reset_key_down(&mut self) {
        self.in_key_down = false;
        self.key_down_origin = None;
        self.key_down_aborted = false;
        self.had_marked_before_key = false;
        self.handled_by_ime = false;
        self.saw_command = false;
        wipe_opt_string(&mut self.pending_insert);
    }

    /// `take_composition` wipes and drops any active composition and returns its previous owner.
    pub fn take_composition(&mut self) -> Option<DiscardedComposition> {
        let had = self.marked.is_some();
        wipe_opt_string(&mut self.marked);
        let owner = self.composing_node.take();
        self.committing_owner = None;
        self.saw_published_marked = false;
        if had {
            self.plain_widths.cancel_mark();
            self.advance_epoch();
        }
        had.then_some(DiscardedComposition { owner })
    }

    /// `clear_composition` wipes and drops any active composition text without emitting an event.
    pub fn clear_composition(&mut self) -> bool {
        self.take_composition().is_some()
    }

    /// `sync_focus` drops any active composition when focus moves away from its owning node.
    pub fn sync_focus(&mut self, current_focus: Option<NodeId>) -> bool {
        if self.in_key_down && current_focus != self.key_down_origin {
            self.abort_key_down();
        }
        if self.marked.is_some() && self.composing_node != current_focus {
            self.clear_composition()
        } else {
            false
        }
    }

    /// `sync_snapshot` drops any active composition when focus moves, turns secure or the owning
    /// widget clears or materializes its published marked range.
    pub fn sync_snapshot(&mut self, snapshot: &A11ySnapshot) -> Option<DiscardedComposition> {
        let secure = is_secure_focus(snapshot);
        if self.in_key_down && (snapshot.focus != self.key_down_origin || secure) {
            self.abort_key_down();
        }
        if secure {
            self.plain_widths.clear();
        }
        let wrong_node = self.composing_node != snapshot.focus;
        if self.marked.is_some() && (wrong_node || secure) {
            return self.take_composition();
        }
        self.sync_same_node_marked(snapshot)
    }

    /// `begin_key_down` records `focus` and prepares per-keystroke tracking before
    /// `interpretKeyEvents:`.
    pub fn begin_key_down(&mut self, focus: Option<NodeId>) {
        let had_marked = self.marked.is_some();
        self.reset_key_down();
        self.in_key_down = true;
        self.key_down_origin = focus;
        self.had_marked_before_key = had_marked;
    }

    /// `set_marked_text` updates active composition text and returns ordered toolkit events.
    pub fn set_marked_text(
        &mut self,
        snapshot: &A11ySnapshot,
        mut text: String,
        selected: Utf16Range,
        replacement: Utf16Range,
    ) -> Vec<Event> {
        if self.blocks_callback(snapshot) {
            wipe_string(&mut text);
            return Vec::new();
        }
        let mut out = Vec::new();
        self.flush_pending_insert(&mut out);
        self.handled_by_ime = true;
        let rep = self.clamp_replacement(snapshot, replacement);
        if let Some(range) = rep {
            out.push(Event::ImeReplace {
                range,
                text: String::new(),
            });
        }
        self.plain_widths.record_mark(snapshot, rep, &text);
        let caret = self.store_marked(&text, selected.location, snapshot.focus);
        out.push(Event::ImePreedit { text, caret });
        out
    }

    pub(crate) fn clamp_replacement(
        &self,
        snapshot: &A11ySnapshot,
        replacement: Utf16Range,
    ) -> Option<(usize, usize)> {
        clamp_replacement_range_with_widths(
            snapshot,
            &self.plain_widths,
            self.marked.as_deref(),
            replacement,
        )
    }

    /// `unmark_text` commits active marked text when present.
    pub fn unmark_text(&mut self, snapshot: &A11ySnapshot) -> Vec<Event> {
        if self.blocks_callback(snapshot) || self.marked.is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.flush_pending_insert(&mut out);
        if let Some(marked) = self.marked.take() {
            self.plain_widths.commit_mark();
            self.advance_epoch();
            self.committing_owner = self.composing_node.take();
            self.saw_published_marked = false;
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
        mut text: String,
        replacement: Utf16Range,
    ) -> Vec<Event> {
        if self.blocks_callback(snapshot) {
            wipe_string(&mut text);
            return Vec::new();
        }
        if self.replaces_text(snapshot, replacement) {
            return self.insert_replacement(snapshot, text, replacement);
        }
        if self.marked.is_some() {
            wipe_opt_string(&mut self.marked);
            self.plain_widths.record_insert(snapshot, None, &text);
            return self.commit_marked(text);
        }
        if self.in_key_down && !self.handled_by_ime && !self.had_marked_before_key {
            self.buffer_pending_insert(text);
            return Vec::new();
        }
        let cleaned = clean_typed_text(&text);
        wipe_string(&mut text);
        if let Some(ref s) = cleaned {
            self.plain_widths.record_insert(snapshot, None, s);
        }
        cleaned.map(Event::Text).into_iter().collect()
    }

    /// `replaces_text` reports whether `replacement` names published text to replace. A field
    /// without `TextInfo` reports only its marked range, so there a replacement of exactly that
    /// range commits instead. Any other range there names nothing and inserts nothing.
    fn replaces_text(&self, snapshot: &A11ySnapshot, replacement: Utf16Range) -> bool {
        let bare = focused_node(snapshot).is_some_and(|n| n.text.is_none());
        let marked = marked_range_from_snapshot(snapshot, self);
        replacement.location != NS_NOT_FOUND && !(bare && replacement == marked)
    }

    /// `finish_key_down` returns any buffered plain key and text events and resets `keyDown:`
    /// tracking.
    pub fn finish_key_down(&mut self, key_event: Option<Event>) -> Vec<Event> {
        let mut key_event = WipeOptEvent(key_event);
        let mut inserted = self.pending_insert.take();
        let suppress = self.key_down_aborted
            || self.handled_by_ime
            || self.marked.is_some()
            || (self.had_marked_before_key && !self.saw_command);
        self.reset_key_down();
        if suppress {
            wipe_opt_string(&mut inserted);
            return Vec::new();
        }
        plain_key_events(key_event.0.take(), inserted)
    }
}
