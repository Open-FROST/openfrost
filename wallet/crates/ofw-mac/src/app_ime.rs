//! This module connects `NSTextInputClient` callbacks to the main-thread `App` and `ImeState`.

use ofw_ui::{Event, Rect};

use crate::app::{self, with_state, with_state_mut};
use crate::objc::Id;
use crate::secure::{plan_key_down, KeyDownPlan};
use crate::text_input::{
    first_rect_from_snapshot, marked_range_from_snapshot, selected_range_from_snapshot,
    substring_from_snapshot, Utf16Range,
};
use crate::view;

pub fn key_down_plan(key_event: Option<Event>, characters: Option<&str>) -> KeyDownPlan {
    with_state(|s| plan_key_down(&s.app.a11y_snapshot(), key_event, characters))
        .unwrap_or(KeyDownPlan::Ime)
}

/// # Safety
///
/// `view_ptr` must be null or a live `OFWView` instance.
pub unsafe fn discard_composition(view_ptr: Id) {
    let had = with_state_mut(|state| state.ime.clear_composition()).unwrap_or(false);
    if had {
        // SAFETY: `view_ptr` is null or a live `OFWView` by caller contract.
        unsafe { view::discard_input_context(view_ptr) };
    }
}

pub fn reset_key_down() {
    with_state_mut(|state| state.ime.reset_key_down());
}

pub fn begin_key_down() {
    with_state_mut(|state| state.ime.begin_key_down());
}

pub fn finish_key_down(key_event: Option<Event>) {
    let events = with_state_mut(|state| state.ime.finish_key_down(key_event)).unwrap_or_default();
    for ev in events {
        app::dispatch_event(ev);
    }
}

pub fn insert_text(text: String, replacement: Utf16Range) {
    let events = with_state_mut(|state| {
        let snap = state.app.a11y_snapshot();
        state.ime.insert_text(&snap, text, replacement)
    })
    .unwrap_or_default();
    for ev in events {
        app::dispatch_event(ev);
    }
}

pub fn do_command() {
    with_state_mut(|state| state.ime.do_command());
}

pub fn set_marked_text(text: String, selected: Utf16Range, replacement: Utf16Range) {
    let events = with_state_mut(|state| {
        let snap = state.app.a11y_snapshot();
        state
            .ime
            .set_marked_text(&snap, text, selected, replacement)
    })
    .unwrap_or_default();
    for ev in events {
        app::dispatch_event(ev);
    }
}

pub fn unmark_text() {
    let events = with_state_mut(|state| {
        let snap = state.app.a11y_snapshot();
        state.ime.unmark_text(&snap)
    })
    .unwrap_or_default();
    for ev in events {
        app::dispatch_event(ev);
    }
}

pub fn has_marked_text() -> bool {
    with_state(|state| state.ime.has_marked_text()).unwrap_or(false)
}

pub fn selected_range() -> Utf16Range {
    with_state(|state| selected_range_from_snapshot(&state.app.a11y_snapshot()))
        .unwrap_or(Utf16Range::NOT_FOUND)
}

pub fn marked_range() -> Utf16Range {
    with_state(|state| marked_range_from_snapshot(&state.app.a11y_snapshot(), &state.ime))
        .unwrap_or(Utf16Range::NOT_FOUND)
}

pub fn substring(proposed: Utf16Range) -> Option<(String, Utf16Range)> {
    with_state(|state| substring_from_snapshot(&state.app.a11y_snapshot(), proposed)).flatten()
}

pub fn first_rect(proposed: Utf16Range) -> (Rect, Utf16Range) {
    with_state(|state| first_rect_from_snapshot(&state.app.a11y_snapshot(), proposed))
        .unwrap_or((Rect::ZERO, Utf16Range::NOT_FOUND))
}

pub fn character_index(point: ofw_ui::Point) -> usize {
    with_state(|state| {
        crate::text_input::character_index_from_snapshot(&state.app.a11y_snapshot(), point)
    })
    .unwrap_or(crate::text_input::NS_NOT_FOUND)
}
