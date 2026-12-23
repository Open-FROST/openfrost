//! This module wipes string-carrying [`Event`] buffers with volatile zeroing, and clears the typed
//! character a key event carries as a best effort.

use ofw_secret::Secret;

use crate::event::{Event, Key, Mods};

/// `wipe_string` empties `text` and zeroes every byte of its heap allocation before freeing the
/// buffer.
pub fn wipe_string(text: &mut String) {
    let mut bytes = std::mem::take(text).into_bytes();
    let cap = bytes.capacity();
    if cap > 0 {
        bytes.resize(cap, 0);
        ofw_secret::wipe(&mut bytes);
    }
}

impl Event {
    /// `take_text` moves typed, pasted or committed text into a [`Secret`] and wipes the event
    /// buffer in place. It returns `None` for other event variants.
    pub fn take_text(&mut self) -> Option<Secret> {
        match self {
            Event::Text(text) | Event::Paste(text) | Event::ImeCommit(text) => {
                let secret = Secret::from_bytes(text.as_bytes());
                wipe_string(text);
                Some(secret)
            }
            _ => None,
        }
    }

    /// `wipe_text` zeroes and clears every string buffer held by this event. It also resets the
    /// preedit caret offset to zero, and clears the character and modifiers of a typing key as a
    /// best effort: those are plain stores, which the compiler may still remove.
    pub fn wipe_text(&mut self) {
        match self {
            Event::Text(text)
            | Event::Paste(text)
            | Event::ImeCommit(text)
            | Event::ImeReplace { text, .. } => wipe_string(text),
            Event::ImePreeditRange {
                text, selection, ..
            } => {
                wipe_string(text);
                *selection = (0, 0);
            }
            Event::ImePreedit { text, caret } => {
                wipe_string(text);
                *caret = 0;
            }
            Event::Key { key, mods, .. } => wipe_typed_key(key, mods),
            Event::MouseDown { .. }
            | Event::MouseUp { .. }
            | Event::MouseMove { .. }
            | Event::Scroll { .. }
            | Event::MenuCommand(_)
            | Event::ImeUnmark
            | Event::FocusWindow(_) => {}
        }
    }
}

/// `wipe_typed_key` overwrites a character or space key, and the modifiers that cased it, with
/// `Key::Char('\0')` and no modifiers. A named key carries no typed text and stays. This crate
/// forbids `unsafe`, so the stores cannot be volatile, and the wipe is a best effort: `black_box`
/// makes their removal unlikely but does not guarantee it. A host that needs the guarantee
/// overwrites the fields with volatile stores itself, as `ofw-mac` does before it calls this.
fn wipe_typed_key(key: &mut Key, mods: &mut Mods) {
    if matches!(key, Key::Char(_) | Key::Space) {
        *key = Key::Char('\0');
        *mods = Mods::NONE;
        std::hint::black_box((key, mods));
    }
}
