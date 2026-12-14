//! This module connects `NSTextInputClient` callbacks to the main-thread `App` and `ImeState`.

use std::cell::Cell;

use ofw_ui::{A11ySnapshot, Event, Handled, Mods, NodeId, Rect};

use crate::app::{self, active_handles, try_with_state, with_state, with_state_mut};
use crate::app_host::{deliver_to_node_mut, reconcile_secure_input};
use crate::effects::is_secure_focus;
use crate::objc::Id;
use crate::secure::{allows_direct_event, filter_direct_batch, plan_key_down, KeyDownPlan};
use crate::text_input::{
    character_index_from_snapshot, drive_ime_batch, drive_ime_begin_key_down, drive_ime_discard,
    drive_ime_finish_key_down, drive_ime_insert_text, drive_ime_key_down,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_unmark_text,
    first_rect_from_snapshot, marked_range_from_snapshot, with_substring, EventBatch,
    ImeDriverHost, ImeState, TextInputHost, Utf16Range, NS_NOT_FOUND,
};
use crate::text_input_query::selected_range_with_ime;
use crate::view;
use crate::wipe::WipeString;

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

/// `record_key_down` tracks a physical press and reports whether `keyDown:` may go on. It refuses
/// an auto-repeat of a key held since a secure field had focus, unless that field kept focus
/// throughout.
pub fn record_key_down(key_code: u16, ev: Option<&Event>, is_repeat: bool) -> bool {
    with_state_mut(|s| {
        if !s.window_open {
            return true;
        }
        let snap = s.app.a11y_snapshot();
        let changes = s.app.focus_changes();
        s.pressed_secure_keys
            .record_key_down_repeat(key_code, &snap, ev, is_repeat, changes)
    })
    .unwrap_or(true)
}

/// `allow_key_up` reports whether a `keyUp:` may dispatch. It follows its press, so a release of
/// typing that unconfirmed secure input stopped drops too. The typing filter judges the release
/// with the modifiers of its press, since the user may lift Command or Control before the key.
pub fn allow_key_up(key_code: u16, ev: &Event) -> bool {
    with_state_mut(|s| {
        if !s.window_open {
            return false;
        }
        let snap = s.app.a11y_snapshot();
        let changes = s.app.focus_changes();
        s.secure_input.set_secure_focus(is_secure_focus(&snap));
        let pressed = key_as_pressed(ev, s.pressed_secure_keys.press_mods(key_code));
        let typing_ok = allows_direct_event(&s.secure_input, pressed.as_ref().unwrap_or(ev));
        s.pressed_secure_keys
            .allow_key_up(key_code, &snap, ev, changes)
            && typing_ok
    })
    .unwrap_or(false)
}

/// `key_as_pressed` gives the key release `ev` the modifiers `press_mods` of its tracked press.
fn key_as_pressed(ev: &Event, press_mods: Option<Mods>) -> Option<Event> {
    match (ev, press_mods) {
        (Event::Key { key, down, .. }, Some(mods)) => Some(Event::Key {
            key: *key,
            mods,
            down: *down,
        }),
        _ => None,
    }
}

pub fn deliver_direct_secure(batch: EventBatch) {
    if !is_window_open() {
        return;
    }
    reconcile_secure_input();
    let allowed = with_state(|s| s.window_open.then_some(s.secure_input))
        .flatten()
        .and_then(|sec| filter_direct_batch(&sec, batch));
    let Some(batch) = allowed else {
        return;
    };
    let before = with_state(|s| s.app.focus_changes()).unwrap_or_default();
    discard_composition();
    let after = with_state(|s| s.app.focus_changes()).unwrap_or_default();
    if after != before || !is_window_open() {
        return;
    }
    drive_ime_batch(&mut MacTextInputHost, batch);
}

pub fn key_down_plan(key_event: Option<Event>, characters: Option<&str>) -> KeyDownPlan {
    with_state(|s| {
        s.window_open
            .then(|| plan_key_down(&s.app.a11y_snapshot(), key_event, characters))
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

pub fn begin_key_down() -> bool {
    is_window_open() && drive_ime_begin_key_down(&mut MacTextInputHost)
}

pub fn finish_key_down(key_event: Option<Event>) {
    if is_window_open() {
        drive_ime_finish_key_down(&mut MacTextInputHost, key_event);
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

pub fn selected_range() -> Utf16Range {
    try_with_state(|state| {
        state
            .window_open
            .then(|| selected_range_with_ime(&state.app.a11y_snapshot(), &state.ime))
    })
    .flatten()
    .unwrap_or(Utf16Range::NOT_FOUND)
}

pub fn marked_range() -> Utf16Range {
    try_with_state(|state| {
        state
            .window_open
            .then(|| marked_range_from_snapshot(&state.app.a11y_snapshot(), &state.ime))
    })
    .flatten()
    .unwrap_or(Utf16Range::NOT_FOUND)
}

/// `substring` lends `f` the focused text in `proposed` from a snapshot taken out of `STATE`, so
/// `f` may message Objective-C and the text is never copied.
pub fn substring<R>(proposed: Utf16Range, f: impl FnOnce(&str, Utf16Range) -> R) -> Option<R> {
    let snapshot = try_with_state(|s| s.window_open.then(|| s.app.a11y_snapshot())).flatten()?;
    with_substring(&snapshot, proposed, f)
}

pub fn first_rect(proposed: Utf16Range) -> (Rect, Utf16Range) {
    try_with_state(|state| {
        state
            .window_open
            .then(|| first_rect_from_snapshot(&state.app.a11y_snapshot(), proposed))
    })
    .flatten()
    .unwrap_or((Rect::ZERO, Utf16Range::NOT_FOUND))
}

pub fn character_index(point: ofw_ui::Point) -> usize {
    try_with_state(|state| {
        state
            .window_open
            .then(|| character_index_from_snapshot(&state.app.a11y_snapshot(), point))
    })
    .flatten()
    .unwrap_or(NS_NOT_FOUND)
}
