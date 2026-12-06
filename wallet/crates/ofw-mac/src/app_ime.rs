//! This module connects `NSTextInputClient` callbacks to the main-thread `App` and `ImeState`.

use ofw_ui::{Event, Rect};

use crate::app::{self, with_state, with_state_mut};
use crate::text_input::{
    first_rect_from_snapshot, marked_range_from_snapshot, selected_range_from_snapshot,
    substring_from_snapshot, Utf16Range,
};

pub fn begin_key_down() {
    with_state_mut(|state| state.ime.begin_key_down());
}

pub fn finish_key_down(key_event: Option<Event>) {
    let events = with_state_mut(|state| state.ime.finish_key_down(key_event)).unwrap_or_default();
    for ev in events {
        app::dispatch_event(ev);
    }
}

pub fn insert_text(text: String) {
    let immediate = with_state_mut(|state| state.ime.insert_text(text)).flatten();
    if let Some(ev) = immediate {
        app::dispatch_event(ev);
    }
}

pub fn do_command() {
    with_state_mut(|state| state.ime.do_command());
}

pub fn set_marked_text(text: String, selected: Utf16Range) {
    let event = with_state_mut(|state| state.ime.set_marked_text(text, selected));
    if let Some(ev) = event {
        app::dispatch_event(ev);
    }
}

pub fn unmark_text() {
    let event = with_state_mut(|state| state.ime.unmark_text()).flatten();
    if let Some(ev) = event {
        app::dispatch_event(ev);
    }
}

pub fn discard_marked_text() {
    if has_marked_text() {
        unmark_text();
    }
}

pub fn has_marked_text() -> bool {
    with_state(|state| state.ime.has_marked_text()).unwrap_or(false)
}

pub fn selected_range() -> Utf16Range {
    with_state(|state| selected_range_from_snapshot(&state.app.a11y_snapshot(), &state.ime))
        .unwrap_or_default()
}

pub fn marked_range() -> Utf16Range {
    with_state(|state| marked_range_from_snapshot(&state.app.a11y_snapshot(), &state.ime))
        .unwrap_or(Utf16Range::NOT_FOUND)
}

pub fn substring(proposed: Utf16Range) -> Option<(String, Utf16Range)> {
    with_state(|state| substring_from_snapshot(&state.app.a11y_snapshot(), proposed)).flatten()
}

pub fn first_rect(proposed: Utf16Range) -> Rect {
    with_state(|state| first_rect_from_snapshot(&state.app.a11y_snapshot(), proposed))
        .unwrap_or(Rect::ZERO)
}
