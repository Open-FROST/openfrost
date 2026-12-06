//! This module holds platform-free `NSTextInputClient` state and UTF-16 range conversions.

use ofw_ui::{A11ySnapshot, Event, Rect};

use crate::events::is_control_only;

/// This constant matches Foundation's `NSNotFound` (`NSIntegerMax`) on 64-bit platforms.
pub const NS_NOT_FOUND: usize = isize::MAX as usize;
const FALLBACK_CARET_HEIGHT: f32 = 20.0;

/// `Utf16Range` mirrors Foundation's `NSRange` in UTF-16 code units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Utf16Range {
    /// This field holds the starting offset in UTF-16 code units.
    pub location: usize,
    /// This field holds the span length in UTF-16 code units.
    pub length: usize,
}

impl Utf16Range {
    /// This range represents an absent marked or selected range (`{NSNotFound, 0}`).
    pub const NOT_FOUND: Utf16Range = Utf16Range {
        location: NS_NOT_FOUND,
        length: 0,
    };

    /// `new` builds a UTF-16 range from `location` and `length`.
    pub const fn new(location: usize, length: usize) -> Utf16Range {
        Utf16Range { location, length }
    }
}

/// `ImeState` tracks active `NSTextInputClient` composition and keystroke dispatch state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImeState {
    marked: Option<String>,
    marked_selected: Utf16Range,
    in_key_down: bool,
    had_marked_before_key: bool,
    saw_marked: bool,
    saw_unmark: bool,
    saw_command: bool,
    pending_insert: Option<String>,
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

    /// `marked_range` returns the active marked range in UTF-16 units or `NOT_FOUND`.
    pub fn marked_range(&self) -> Utf16Range {
        match &self.marked {
            Some(text) => Utf16Range::new(0, utf16_len(text)),
            None => Utf16Range::NOT_FOUND,
        }
    }

    /// `selected_range` returns the fallback selection range in UTF-16 units.
    pub fn selected_range(&self) -> Utf16Range {
        if self.marked.is_some() {
            self.marked_selected
        } else {
            Utf16Range::new(0, 0)
        }
    }

    /// `begin_key_down` prepares per-keystroke tracking before `interpretKeyEvents:`.
    pub fn begin_key_down(&mut self) {
        self.in_key_down = true;
        self.had_marked_before_key = self.marked.is_some();
        self.saw_marked = false;
        self.saw_unmark = false;
        self.saw_command = false;
        self.pending_insert = None;
    }

    /// `set_marked_text` updates active composition text and returns the preedit event.
    pub fn set_marked_text(&mut self, text: String, selected: Utf16Range) -> Event {
        self.saw_marked = true;
        if text.is_empty() {
            self.marked = None;
            self.marked_selected = Utf16Range::default();
            return Event::ImePreedit { text, caret: 0 };
        }
        let caret = utf16_offset_to_scalar(&text, selected.location);
        self.marked = Some(text.clone());
        self.marked_selected = selected;
        Event::ImePreedit { text, caret }
    }

    /// `unmark_text` clears active composition text and returns a clearing preedit event.
    pub fn unmark_text(&mut self) -> Option<Event> {
        self.saw_unmark = true;
        self.marked.take()?;
        self.marked_selected = Utf16Range::default();
        Some(Event::ImePreedit {
            text: String::new(),
            caret: 0,
        })
    }

    /// `do_command` notes that AppKit dispatched a command selector during `interpretKeyEvents:`.
    pub fn do_command(&mut self) {
        self.saw_command = true;
    }

    /// `insert_text` queues text during `keyDown:` or emits an immediate event outside `keyDown:`.
    pub fn insert_text(&mut self, text: String) -> Option<Event> {
        if self.in_key_down {
            self.marked = None;
            self.marked_selected = Utf16Range::default();
            match &mut self.pending_insert {
                Some(existing) => existing.push_str(&text),
                None => self.pending_insert = Some(text),
            }
            return None;
        }
        if self.marked.take().is_some() {
            self.marked_selected = Utf16Range::default();
            return Some(Event::ImeCommit(text));
        }
        (!text.is_empty() && !is_control_only(&text)).then_some(Event::Text(text))
    }

    /// `finish_key_down` returns the ordered toolkit events produced for one `keyDown:`.
    pub fn finish_key_down(&mut self, key_event: Option<Event>) -> Vec<Event> {
        self.in_key_down = false;
        let inserted = self.pending_insert.take();
        if self.had_marked_before_key {
            if let Some(text) = inserted {
                return vec![Event::ImeCommit(text)];
            }
            if self.saw_marked || self.saw_unmark || self.marked.is_some() || !self.saw_command {
                return Vec::new();
            }
        } else if self.saw_marked || self.marked.is_some() {
            return Vec::new();
        }
        plain_key_events(key_event, inserted)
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
        if let Some(text) = inserted {
            if !text.is_empty() && !is_control_only(&text) {
                events.push(Event::Text(text));
            }
        }
    }
    events
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `utf16_offset_to_scalar` converts a UTF-16 code unit offset in `text` to a Unicode scalar offset.
pub fn utf16_offset_to_scalar(text: &str, utf16_offset: usize) -> usize {
    let mut units = 0usize;
    for (idx, ch) in text.chars().enumerate() {
        let next = units.saturating_add(ch.len_utf16());
        if utf16_offset < next {
            return idx;
        }
        units = next;
    }
    text.chars().count()
}

/// `scalar_offset_to_utf16` converts a Unicode scalar offset in `text` to a UTF-16 code unit offset.
pub fn scalar_offset_to_utf16(text: &str, scalar_offset: usize) -> usize {
    text.chars().take(scalar_offset).map(char::len_utf16).sum()
}

/// `scalar_range_to_utf16` converts a Unicode scalar `(start, end)` span to a [`Utf16Range`].
pub fn scalar_range_to_utf16(text: &str, range: (usize, usize)) -> Utf16Range {
    let start = scalar_offset_to_utf16(text, range.0);
    let end = scalar_offset_to_utf16(text, range.1.max(range.0));
    Utf16Range::new(start, end.saturating_sub(start))
}

/// `slice_utf16_range` slices `text` by `proposed`, clamping and snapping to scalar boundaries.
pub fn slice_utf16_range(text: &str, proposed: Utf16Range) -> Option<(String, Utf16Range)> {
    let total = utf16_len(text);
    if proposed.location == NS_NOT_FOUND || proposed.location > total {
        return None;
    }
    let want_end = proposed.location.saturating_add(proposed.length).min(total);
    let (start_byte, start_u16) = snap_start_utf16(text, proposed.location);
    let (end_byte, end_u16) = snap_end_utf16(text, want_end, start_byte, start_u16);
    Some((
        text[start_byte..end_byte].to_string(),
        Utf16Range::new(start_u16, end_u16.saturating_sub(start_u16)),
    ))
}

fn snap_start_utf16(text: &str, target: usize) -> (usize, usize) {
    let mut u16_pos = 0;
    for (byte_idx, ch) in text.char_indices() {
        let next = u16_pos + ch.len_utf16();
        if target < next {
            return (byte_idx, u16_pos);
        }
        u16_pos = next;
    }
    (text.len(), u16_pos)
}

fn snap_end_utf16(text: &str, target: usize, min_byte: usize, min_u16: usize) -> (usize, usize) {
    if target <= min_u16 {
        return (min_byte, min_u16);
    }
    let mut u16_pos = min_u16;
    for (rel_byte, ch) in text[min_byte..].char_indices() {
        u16_pos += ch.len_utf16();
        let after_byte = min_byte + rel_byte + ch.len_utf8();
        if u16_pos >= target {
            return (after_byte, u16_pos);
        }
    }
    (text.len(), u16_pos)
}

fn focused_node(snapshot: &A11ySnapshot) -> Option<&ofw_ui::A11yNode> {
    snapshot.focus.and_then(|id| snapshot.node(id))
}

/// `selected_range_from_snapshot` reads the focused field selection range in UTF-16 code units.
pub fn selected_range_from_snapshot(snapshot: &A11ySnapshot, ime: &ImeState) -> Utf16Range {
    focused_node(snapshot)
        .and_then(|n| n.text.as_ref())
        .map_or_else(
            || ime.selected_range(),
            |info| scalar_range_to_utf16(&info.value, info.selection),
        )
}

/// `marked_range_from_snapshot` reads the active marked range in UTF-16 code units.
pub fn marked_range_from_snapshot(snapshot: &A11ySnapshot, ime: &ImeState) -> Utf16Range {
    if !ime.has_marked_text() {
        return Utf16Range::NOT_FOUND;
    }
    focused_node(snapshot)
        .and_then(|n| n.text.as_ref())
        .and_then(|info| {
            info.marked_range
                .map(|r| scalar_range_to_utf16(&info.value, r))
        })
        .unwrap_or_else(|| ime.marked_range())
}

/// `substring_from_snapshot` returns the focused plain text field substring for `proposed`.
pub fn substring_from_snapshot(
    snapshot: &A11ySnapshot,
    proposed: Utf16Range,
) -> Option<(String, Utf16Range)> {
    let info = focused_node(snapshot)?.text.as_ref()?;
    slice_utf16_range(&info.value, proposed)
}

/// `first_rect_from_snapshot` returns logical view bounds for the IME candidate popup window.
pub fn first_rect_from_snapshot(snapshot: &A11ySnapshot, proposed: Utf16Range) -> Rect {
    let fallback = Rect::new(0.0, 0.0, 1.0, FALLBACK_CARET_HEIGHT);
    let Some(node) = focused_node(snapshot) else {
        return fallback;
    };
    if let Some(info) = &node.text {
        let start = utf16_offset_to_scalar(&info.value, proposed.location);
        let end = utf16_offset_to_scalar(
            &info.value,
            proposed.location.saturating_add(proposed.length),
        );
        if let Some(rect) = info.range_bounds((start, end)).filter(|r| !r.is_empty()) {
            return rect;
        }
    }
    if node.bounds.is_empty() {
        fallback
    } else {
        node.bounds
    }
}
