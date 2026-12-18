//! This module provides wipe-on-drop guards for sensitive keyboard, paste and IME text buffers.

#![forbid(unsafe_code)]

use std::ops::Deref;

use ofw_ui::{wipe_string, Event};

use crate::key_wipe::wipe_event;

/// `WipeString` owns a `String` and zeroes its heap buffer via [`wipe_string`] on drop.
pub(crate) struct WipeString(String);

impl WipeString {
    pub(crate) fn new(text: String) -> WipeString {
        WipeString(text)
    }

    pub(crate) fn take(&mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

impl Deref for WipeString {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl Drop for WipeString {
    fn drop(&mut self) {
        wipe_string(&mut self.0);
    }
}

/// `WipeEventGuard` wipes an [`Event`] in place on drop, including during a panic unwind.
pub(crate) struct WipeEventGuard<'a>(pub(crate) &'a mut Event);

impl Drop for WipeEventGuard<'_> {
    fn drop(&mut self) {
        wipe_event(self.0);
    }
}

/// `WipeOptEvent` owns an optional event, such as a translated key, and wipes it on drop,
/// including during a panic unwind.
pub(crate) struct WipeOptEvent(pub(crate) Option<Event>);

impl Drop for WipeOptEvent {
    fn drop(&mut self) {
        if let Some(ev) = &mut self.0 {
            wipe_event(ev);
        }
    }
}

/// `WipeEvents` owns a batch of [`Event`] values and wipes every remaining entry on drop.
pub(crate) struct WipeEvents(pub(crate) Vec<Event>);

impl Drop for WipeEvents {
    fn drop(&mut self) {
        for ev in &mut self.0 {
            wipe_event(ev);
        }
    }
}

/// `wipe_opt_string` wipes and clears an optional `String` in place.
pub(crate) fn wipe_opt_string(slot: &mut Option<String>) {
    if let Some(mut text) = slot.take() {
        wipe_string(&mut text);
    }
}
