//! This module connects `NSTextInputClient` callbacks to the main-thread `App` and `ImeState`.

use ofw_ui::{A11ySnapshot, Event, Handled, NodeId, Rect};

use crate::app::{self, with_state, with_state_mut};
use crate::objc::Id;
use crate::secure::{plan_key_down, KeyDownPlan};
use crate::text_input::{
    drive_batch, first_rect_from_snapshot, marked_range_from_snapshot,
    selected_range_from_snapshot, substring_from_snapshot, EventBatch, TextInputHost, Utf16Range,
};
use crate::view;

struct MacTextInputHost;

impl TextInputHost for MacTextInputHost {
    fn snapshot(&self) -> A11ySnapshot {
        with_state(|s| s.app.a11y_snapshot()).expect("AppState exists during callback")
    }

    fn focus(&self) -> Option<NodeId> {
        with_state(|s| s.app.focus()).flatten()
    }

    fn dispatch(&mut self, ev: Event) -> Handled {
        app::dispatch_event(ev)
    }
}

pub fn deliver_batch(batch: EventBatch) {
    if with_state(|_| ()).is_some() {
        drive_batch(&mut MacTextInputHost, batch);
    }
}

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
    let batch = with_state_mut(|state| {
        EventBatch::new(state.app.focus(), state.ime.finish_key_down(key_event))
    });
    if let Some(batch) = batch {
        drive_batch(&mut MacTextInputHost, batch);
    }
}

pub fn insert_text(text: String, replacement: Utf16Range) {
    let batch = with_state_mut(|state| {
        let snap = state.app.a11y_snapshot();
        EventBatch::new(snap.focus, state.ime.insert_text(&snap, text, replacement))
    });
    if let Some(batch) = batch {
        drive_batch(&mut MacTextInputHost, batch);
    }
}

pub fn do_command() {
    with_state_mut(|state| state.ime.do_command());
}

pub fn set_marked_text(text: String, selected: Utf16Range, replacement: Utf16Range) {
    let batch = with_state_mut(|state| {
        let snap = state.app.a11y_snapshot();
        let events = state
            .ime
            .set_marked_text(&snap, text, selected, replacement);
        EventBatch::new(snap.focus, events)
    });
    if let Some(batch) = batch {
        drive_batch(&mut MacTextInputHost, batch);
    }
}

pub fn unmark_text() {
    let batch = with_state_mut(|state| {
        let snap = state.app.a11y_snapshot();
        EventBatch::new(snap.focus, state.ime.unmark_text(&snap))
    });
    if let Some(batch) = batch {
        drive_batch(&mut MacTextInputHost, batch);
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
