//! This module wipes string-carrying [`Event`] buffers with volatile zeroing.

use ofw_secret::Secret;

use crate::event::Event;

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
    /// preedit caret offset to zero.
    pub fn wipe_text(&mut self) {
        match self {
            Event::Text(text)
            | Event::Paste(text)
            | Event::ImeCommit(text)
            | Event::ImeReplace { text, .. } => wipe_string(text),
            Event::ImePreedit { text, caret } => {
                wipe_string(text);
                *caret = 0;
            }
            Event::MouseDown { .. }
            | Event::MouseUp { .. }
            | Event::MouseMove { .. }
            | Event::Scroll { .. }
            | Event::Key { .. }
            | Event::MenuCommand(_)
            | Event::FocusWindow(_) => {}
        }
    }
}
