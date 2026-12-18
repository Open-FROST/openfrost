//! This module wipes an [`Event`] before its buffer is freed. The character and modifiers of a
//! typing key are overwritten with volatile stores, which the compiler may not remove. `ofw-ui`
//! forbids `unsafe`, so its own clearing of those fields in `Event::wipe_text` is best effort;
//! every event guard in this crate calls `wipe_event` instead.

use std::ptr;

use ofw_ui::{Event, Key, Mods};

/// `wipe_event` wipes `ev` in place. A character or space key and the modifiers that cased it
/// become `Key::Char('\0')` and no modifiers through volatile stores, and `Event::wipe_text`
/// zeroes every string buffer the event holds. A named key carries no typed text and stays.
pub(crate) fn wipe_event(ev: &mut Event) {
    if let Event::Key { key, mods, .. } = ev {
        if matches!(key, Key::Char(_) | Key::Space) {
            // SAFETY: `key` and `mods` are exclusive references to live, aligned fields of `ev`,
            // and each store writes a valid value of the field's type.
            unsafe {
                ptr::write_volatile(key, Key::Char('\0'));
                ptr::write_volatile(mods, Mods::NONE);
            }
        }
    }
    ev.wipe_text();
}
