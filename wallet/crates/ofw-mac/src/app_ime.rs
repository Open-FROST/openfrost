//! This module connects `NSTextInputClient` callbacks to the main-thread `App` and `ImeState`.

use std::cell::Cell;

use ofw_ui::{A11ySnapshot, Event, Handled, NodeId, Rect};

use crate::app::{self, active_handles, with_state, with_state_mut};
use crate::objc::Id;
use crate::secure::{plan_key_down, KeyDownPlan};
use crate::text_input::{
    character_index_from_snapshot, drive_ime_batch, drive_ime_begin_key_down, drive_ime_discard,
    drive_ime_finish_key_down, drive_ime_insert_text, drive_ime_key_down,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_unmark_text,
    first_rect_from_snapshot, marked_range_from_snapshot, selected_range_from_snapshot,
    substring_from_snapshot, EventBatch, ImeDriverHost, ImeState, TextInputHost, Utf16Range,
    NS_NOT_FOUND,
};
use crate::view;

thread_local! {
    static DISCARDING: Cell<bool> = const { Cell::new(false) };
}

fn is_discarding() -> bool {
    DISCARDING.with(Cell::get)
}

pub(crate) fn discard_native_input_context(view_ptr: Id) {
    crate::app_host::reconcile_secure_input();
    let prev = DISCARDING.with(|flag| flag.replace(true));
    // SAFETY: Caller supplies null or the live `OFWView` owned by `STATE`.
    unsafe { view::discard_input_context(view_ptr) };
    DISCARDING.with(|flag| flag.set(prev));
    crate::app_host::reconcile_secure_input();
}

struct MacTextInputHost;

impl TextInputHost for MacTextInputHost {
    fn snapshot(&self) -> A11ySnapshot {
        with_state(|s| s.app.a11y_snapshot()).expect("AppState exists during callback")
    }

    fn focus(&self) -> Option<NodeId> {
        with_state(|s| s.app.focus()).flatten()
    }

    fn focus_changes(&self) -> u64 {
        with_state(|s| s.app.focus_changes()).unwrap_or_default()
    }

    fn dispatch(&mut self, ev: Event) -> Handled {
        app::dispatch_event(ev)
    }

    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled {
        app::deliver_to_node(id, ev)
    }

    fn cancel_composition(&mut self, owner: NodeId) {
        crate::app_host::cancel_composition_of(owner);
    }

    fn discard_input_context(&mut self) {
        crate::app_host::reconcile_secure_input();
        if let Some((view_ptr, _)) = active_handles() {
            discard_native_input_context(view_ptr);
        }
    }

    fn reconcile_secure_input(&mut self) {
        crate::app_host::reconcile_secure_input();
    }
}

impl ImeDriverHost for MacTextInputHost {
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R {
        with_state_mut(|s| f(&mut s.ime)).expect("AppState exists during callback")
    }
}

pub fn deliver_batch(batch: EventBatch) {
    if with_state(|_| ()).is_some() {
        drive_ime_batch(&mut MacTextInputHost, batch);
    }
}

pub fn key_down_plan(key_event: Option<Event>, characters: Option<&str>) -> KeyDownPlan {
    with_state(|s| plan_key_down(&s.app.a11y_snapshot(), key_event, characters))
        .unwrap_or(KeyDownPlan::Ime)
}

pub fn discard_composition() {
    if with_state(|_| ()).is_some() {
        drive_ime_discard(&mut MacTextInputHost);
    }
}

pub fn handle_menu_bar_command(command_id: u32, clipboard_text: Option<String>) {
    if with_state(|_| ()).is_some() {
        drive_ime_menu_bar_command(&mut MacTextInputHost, command_id, clipboard_text);
    }
}

/// `key_down` brackets one `keyDown:` around `run`, so a nested `keyDown:` gets its own pin.
pub fn key_down(run: impl FnOnce()) {
    if with_state(|_| ()).is_some() {
        drive_ime_key_down(&mut MacTextInputHost, |_| run());
    }
}

pub fn begin_key_down() {
    if with_state(|_| ()).is_some() {
        drive_ime_begin_key_down(&mut MacTextInputHost);
    }
}

pub fn finish_key_down(key_event: Option<Event>) {
    if with_state(|_| ()).is_some() {
        drive_ime_finish_key_down(&mut MacTextInputHost, key_event);
    }
}

pub fn insert_text(text: String, replacement: Utf16Range) {
    if !is_discarding() && with_state(|_| ()).is_some() {
        drive_ime_insert_text(&mut MacTextInputHost, text, replacement);
    }
}

pub fn do_command() {
    with_state_mut(|state| state.ime.do_command());
}

pub fn set_marked_text(text: String, selected: Utf16Range, replacement: Utf16Range) {
    if !is_discarding() && with_state(|_| ()).is_some() {
        drive_ime_set_marked_text(&mut MacTextInputHost, text, selected, replacement);
    }
}

pub fn unmark_text() {
    if !is_discarding() && with_state(|_| ()).is_some() {
        drive_ime_unmark_text(&mut MacTextInputHost);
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
    with_state(|state| character_index_from_snapshot(&state.app.a11y_snapshot(), point))
        .unwrap_or(NS_NOT_FOUND)
}
