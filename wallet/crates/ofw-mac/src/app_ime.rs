//! This module connects `NSTextInputClient` callbacks to the main-thread `App` and `ImeState`.

use std::cell::Cell;

use ofw_ui::{A11ySnapshot, Event, Handled, NodeId, Rect};

use crate::app::{self, active_handles, try_with_state, with_state, with_state_mut};
use crate::app_host::{deliver_to_node_mut, reconcile_secure_input};
use crate::objc::Id;
use crate::secure::{plan_key_down, KeyDownPlan};
use crate::text_input::{
    character_index_from_snapshot, drive_ime_batch, drive_ime_begin_key_down, drive_ime_discard,
    drive_ime_finish_key_down, drive_ime_insert_text, drive_ime_key_down,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_unmark_text,
    first_rect_from_snapshot, marked_range_from_snapshot, with_substring, EventBatch,
    ImeDriverHost, ImeState, TextInputHost, Utf16Range, NS_NOT_FOUND,
};
use crate::text_input::{selected_range_from_snapshot, ImeSource};
use crate::view;
use crate::wipe::{WipeOptEvent, WipeString};

thread_local! {
    static DISCARDING: Cell<bool> = const { Cell::new(false) };
}

fn is_discarding() -> bool {
    DISCARDING.with(Cell::get)
}

fn is_window_open() -> bool {
    try_with_state(|s| s.window_open).unwrap_or(false)
}

pub(crate) fn is_live_view(view: Id) -> bool {
    !view.is_null() && try_with_state(|s| s.window_open && s.view == view) == Some(true)
}

pub(crate) fn discard_native_input_context(view_ptr: Id) {
    reconcile_secure_input();
    let valid = try_with_state(|s| s.window_open && s.view == view_ptr && !s.ime.has_marked_text())
        == Some(true);
    if !valid {
        return;
    }
    let prev = DISCARDING.with(|flag| flag.replace(true));
    // SAFETY: `view_ptr` was validated against `STATE.view` on the main thread.
    unsafe { view::discard_input_context(view_ptr) };
    DISCARDING.with(|flag| flag.set(prev));
    reconcile_secure_input();
}

struct MacTextInputHost;

impl TextInputHost for MacTextInputHost {
    fn refuse_ime_edit(&mut self, text: &str, range: Option<(usize, usize)>, marked: bool) -> bool {
        let step = with_state_mut(|s| {
            let before = s.app.a11y_snapshot();
            let effects = s.app.refuse_ime_edit(text, range, marked)?;
            // AppKit may call back during the announcement. Retire this press first.
            s.ime.reject_edit();
            let mut step = s.finish_step(&before, Handled::Yes, effects);
            step.discard = Some(s.view);
            Some(step)
        })
        .flatten();
        let Some(step) = step else { return false };
        crate::app_host::finish_host_step(Some(step));
        true
    }

    fn ime_text(&self) -> Option<ofw_ui::ImeText> {
        with_state(|s| s.app.ime_text()).flatten()
    }

    fn snapshot(&self) -> A11ySnapshot {
        with_state(|s| s.app.a11y_snapshot()).expect("AppState exists during callback")
    }

    fn focus(&self) -> Option<NodeId> {
        with_state(|s| s.app.focus()).flatten()
    }

    fn focus_changes(&self) -> u64 {
        with_state(|s| s.app.focus_changes()).unwrap_or_default()
    }

    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        app::dispatch_event_mut(ev)
    }

    fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> Handled {
        deliver_to_node_mut(id, ev)
    }

    fn cancel_composition(&mut self, owner: NodeId) {
        crate::app_host::cancel_composition_of(owner);
    }

    fn discard_input_context(&mut self) {
        reconcile_secure_input();
        if let Some((view_ptr, _)) = active_handles() {
            discard_native_input_context(view_ptr);
        }
    }

    fn reconcile_secure_input(&mut self) {
        reconcile_secure_input();
    }
}

impl ImeDriverHost for MacTextInputHost {
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R {
        with_state_mut(|s| f(&mut s.ime)).expect("AppState exists during callback")
    }
}

/// `deliver_direct_secure` delivers a direct secure batch that key admission already filtered,
/// after ending any composition, unless that moves focus or closes the window.
pub fn deliver_direct_secure(batch: EventBatch) {
    if !is_window_open() {
        return;
    }
    let before = with_state(|s| s.app.focus_changes()).unwrap_or_default();
    discard_composition();
    let after = with_state(|s| s.app.focus_changes()).unwrap_or_default();
    if after != before || !is_window_open() {
        return;
    }
    drive_ime_batch(&mut MacTextInputHost, batch);
}

pub fn key_down_plan(key_event: Option<Event>, typed: Option<&str>) -> KeyDownPlan {
    let mut key_event = WipeOptEvent(key_event);
    with_state(|s| {
        s.window_open
            .then(|| plan_key_down(&s.app.a11y_snapshot(), key_event.0.take(), typed))
    })
    .flatten()
    .unwrap_or(KeyDownPlan::Ime)
}

pub fn discard_composition() {
    if is_window_open() {
        drive_ime_discard(&mut MacTextInputHost);
    }
}

pub fn handle_menu_bar_command(command_id: u32, clipboard_text: Option<String>) {
    let mut guarded = clipboard_text.map(WipeString::new);
    if is_window_open() {
        drive_ime_menu_bar_command(
            &mut MacTextInputHost,
            command_id,
            guarded.as_mut().map(WipeString::take),
        );
    }
}

/// `key_down` brackets one `keyDown:` around `run`, so a nested `keyDown:` gets its own pin.
pub fn key_down(run: impl FnOnce()) {
    if is_window_open() {
        drive_ime_key_down(&mut MacTextInputHost, |_| run());
    }
}

pub fn begin_key_down(key: Option<&Event>) -> bool {
    if !is_window_open() || !drive_ime_begin_key_down(&mut MacTextInputHost) {
        return false;
    }
    // A document query can flush plain text before finish_key_down sees the key.
    with_state_mut(|s| s.ime.shortcut = crate::text_input_sync::is_shortcut(key));
    true
}

pub fn finish_key_down(key_event: Option<Event>) {
    let mut key_event = WipeOptEvent(key_event);
    if is_window_open() {
        drive_ime_finish_key_down(&mut MacTextInputHost, key_event.0.take());
    }
}

pub fn insert_text(text: String, replacement: Utf16Range) {
    let mut guarded = WipeString::new(text);
    if !is_discarding() && is_window_open() {
        drive_ime_insert_text(&mut MacTextInputHost, guarded.take(), replacement);
    }
}

pub fn do_command() {
    with_state_mut(|state| {
        if state.window_open {
            state.ime.do_command();
        }
    });
}

pub fn set_marked_text(text: String, selected: Utf16Range, replacement: Utf16Range) {
    let mut guarded = WipeString::new(text);
    if !is_discarding() && is_window_open() {
        drive_ime_set_marked_text(&mut MacTextInputHost, guarded.take(), selected, replacement);
    }
}

pub fn unmark_text() {
    if !is_discarding() && is_window_open() {
        drive_ime_unmark_text(&mut MacTextInputHost);
    }
}

pub fn has_marked_text() -> bool {
    try_with_state(|state| state.window_open && state.ime.has_marked_text()).unwrap_or(false)
}

// Take the document out of STATE before any callback can re-enter AppKit.
fn document() -> Option<Box<dyn ImeSource>> {
    if !app::try_with_state_mut(|s| s.window_open)? {
        return None;
    }
    crate::text_input_drive::document(&mut MacTextInputHost).filter(|_| is_window_open())
}

pub fn selected_range() -> Utf16Range {
    document().map_or(Utf16Range::NOT_FOUND, |doc| {
        selected_range_from_snapshot(&*doc)
    })
}

pub fn marked_range() -> Utf16Range {
    let Some(doc) = document() else {
        return Utf16Range::NOT_FOUND;
    };
    try_with_state(|s| marked_range_from_snapshot(&*doc, &s.ime)).unwrap_or(Utf16Range::NOT_FOUND)
}

pub fn substring<R>(proposed: Utf16Range, f: impl FnOnce(&str, Utf16Range) -> R) -> Option<R> {
    with_substring(&*document()?, proposed, f)
}

pub fn first_rect(proposed: Utf16Range) -> (Rect, Utf16Range) {
    document().map_or((Rect::ZERO, Utf16Range::NOT_FOUND), |doc| {
        first_rect_from_snapshot(&*doc, proposed)
    })
}

pub fn character_index(point: ofw_ui::Point) -> usize {
    document().map_or(NS_NOT_FOUND, |doc| {
        character_index_from_snapshot(&*doc, point)
    })
}
