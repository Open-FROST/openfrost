//! This module brackets each `keyDown:`. A `keyDown:` that starts inside another one gets its own
//! pin, and the outer one ends aborted.

use crate::wipe::WipeString;
use ofw_ui::{wipe_string, NodeId};

use crate::text_input::{ImeDriverHost, ImeState, Utf16Range};

/// `OuterKeyDown` holds the origin of a `keyDown:` that a nested `keyDown:` interrupted. The
/// nested call keeps it on its own stack, so any depth of nesting needs no field in `ImeState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OuterKeyDown {
    origin: Option<NodeId>,
}

impl ImeState {
    /// `begin_key_down` records `focus` and prepares per-keystroke tracking before
    /// `interpretKeyEvents:`.
    pub fn begin_key_down(&mut self, focus: Option<NodeId>) {
        let had_marked = self.marked.is_some();
        self.reset_key_down();
        self.in_key_down = true;
        self.key_down_origin = focus;
        self.had_marked_before_key = had_marked;
    }

    /// `enter_key_down` starts a `keyDown:`. It ends every event batch in flight, takes the origin
    /// of any `keyDown:` already in progress and clears key-down tracking for the new one.
    pub(crate) fn enter_key_down(&mut self) -> Option<OuterKeyDown> {
        self.advance_epoch();
        let outer = self.in_key_down.then_some(OuterKeyDown {
            origin: self.key_down_origin,
        });
        self.reset_key_down();
        outer
    }

    /// `leave_key_down` ends a `keyDown:`. An interrupted outer `keyDown:` gets its origin back and
    /// turns aborted. When the `keyDown:` was the outermost one, key-down tracking resets.
    pub(crate) fn leave_key_down(&mut self, outer: Option<OuterKeyDown>) {
        self.reset_key_down();
        if let Some(outer) = outer {
            self.in_key_down = true;
            self.key_down_origin = outer.origin;
            self.abort_key_down();
        }
    }
}

/// `KeyDownBracket` ends a `keyDown:` when it drops. It drops on return and on unwind alike, so a
/// panic caught outside the bracket still hands an interrupted outer `keyDown:` its origin back.
struct KeyDownBracket<'a, H: ImeDriverHost> {
    host: &'a mut H,
    outer: Option<OuterKeyDown>,
}

impl<H: ImeDriverHost> Drop for KeyDownBracket<'_, H> {
    fn drop(&mut self) {
        let outer = self.outer;
        self.host.with_ime(|ime| ime.leave_key_down(outer));
    }
}

/// `drive_ime_key_down` runs one `keyDown:` through `run`. A `keyDown:` that starts while another
/// one runs pins its own focus. When it ends, on return or on unwind, the outer one keeps its
/// origin and turns aborted. The rest of the outer press then delivers nothing. Only the outermost
/// `keyDown:` resets tracking.
pub fn drive_ime_key_down<H: ImeDriverHost>(host: &mut H, run: impl FnOnce(&mut H)) {
    let outer = host.with_ime(ImeState::enter_key_down);
    let bracket = KeyDownBracket { host, outer };
    run(&mut *bracket.host);
}

// A full 65,536-scalar field fits even at four UTF-8 bytes per scalar.
// The callback limit also bounds repeated previews of a mostly full buffer.
const MAX_BYTES: usize = 256 * 1024;
const MAX_CALLBACKS: usize = 64;

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct InsertBudget {
    bytes: usize,
    callbacks: usize,
}

impl InsertBudget {
    fn charge(&mut self, len: usize) -> Option<()> {
        let bytes = self.bytes.checked_add(len)?;
        let callbacks = self.callbacks.checked_add(1)?;
        if bytes > MAX_BYTES || callbacks > MAX_CALLBACKS {
            return None;
        }
        *self = Self { bytes, callbacks };
        Some(())
    }
}

impl ImeState {
    pub(crate) fn buffers_plain_text(&self) -> bool {
        self.in_key_down && !self.handled_by_ime && !self.had_marked_before_key
    }

    // Both entry points charge raw bytes before the preview or the append can join text.
    pub(crate) fn admit_insert(&mut self, replacement: Utf16Range, len: usize) -> bool {
        if self.should_flush_on_insert(replacement) || !self.buffers_plain_text() {
            return true;
        }
        if self.budget.charge(len).is_none() {
            self.abort_key_down();
            return false;
        }
        true
    }

    pub(crate) fn buffer_pending_insert(&mut self, mut text: String) {
        // Keep controls until we know whether the whole press was control-only.
        text.retain(|ch| !crate::events::is_function_key(ch));
        if text.is_empty() {
            wipe_string(&mut text);
            return;
        }
        if let Some(existing) = &mut self.pending_insert {
            // Growing in place could free the old allocation without wiping it.
            let joined = [existing.as_str(), &text].concat();
            wipe_string(existing);
            wipe_string(&mut text);
            *existing = joined;
        } else {
            self.pending_insert = Some(text);
        }
    }

    pub(crate) fn reject_edit(&mut self) {
        self.advance_epoch();
        self.abort_key_down();
        self.mark_handled();
        self.clear_composition();
    }

    pub(crate) fn plain_preview(&self, text: &str) -> Option<WipeString> {
        let clean = crate::events::clean_typed_text;
        let Some(pending) = self.pending_insert.as_deref() else {
            return clean(text).map(WipeString::new);
        };
        let joined = WipeString::new([pending, text].concat());
        clean(&joined).map(WipeString::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_input::{
        drive_begin_key_down, drive_finish_key_down, drive_insert_text, Utf16Range,
    };
    use ofw_ui::{App, Event, TextField, Theme, Widget};

    const NONE: Utf16Range = Utf16Range::NOT_FOUND;
    const FUNCTION_KEY: &str = "\u{F700}";

    #[test]
    fn pending_text_never_retains_function_key_scalars() {
        let app = App::new(Box::new(TextField::new()), Theme::light());
        let snap = app.a11y_snapshot();
        let mut ime = ImeState::new();
        ime.begin_key_down(snap.focus);
        ime.insert_text(&snap, FUNCTION_KEY.into(), NONE);
        assert!(ime.pending_insert.is_none());
        ime.insert_text(&snap, format!("a{FUNCTION_KEY}b"), NONE);
        assert_eq!(ime.pending_insert.as_deref(), Some("ab"));
    }

    #[test]
    fn low_level_inserts_count_even_empty_callbacks() {
        let app = App::new(Box::new(TextField::new()), Theme::light());
        let snap = app.a11y_snapshot();
        let mut ime = ImeState::new();
        ime.begin_key_down(snap.focus);
        ime.insert_text(&snap, "a".into(), NONE);
        for _ in 1..MAX_CALLBACKS {
            ime.insert_text(&snap, String::new(), NONE);
        }
        assert!(!ime.is_key_down_aborted());
        ime.insert_text(&snap, String::new(), NONE);
        assert!(ime.is_key_down_aborted() && ime.pending_insert.is_none());
        assert!(ime
            .finish_key_down(Some(Event::Text("b".into())))
            .is_empty());
    }

    #[test]
    fn pending_byte_limit_counts_filtered_input_and_aborts_one_press() {
        let field = TextField::new();
        let id = field.id();
        let mut app = App::new(Box::new(field), Theme::light());
        assert!(app.set_focus(Some(id)).0);
        let mut ime = ImeState::new();
        assert!(drive_begin_key_down(&mut app, &mut ime));
        drive_insert_text(&mut app, &mut ime, "x".into(), NONE);
        let filtered = FUNCTION_KEY.repeat((MAX_BYTES - 1) / FUNCTION_KEY.len());
        drive_insert_text(&mut app, &mut ime, filtered, NONE);
        assert!(!ime.is_key_down_aborted());
        drive_insert_text(&mut app, &mut ime, FUNCTION_KEY.into(), NONE);
        assert!(ime.is_key_down_aborted() && ime.pending_insert.is_none());
        drive_insert_text(&mut app, &mut ime, "y".into(), NONE);
        drive_finish_key_down(&mut app, &mut ime, None);
        assert!(drive_begin_key_down(&mut app, &mut ime));
        drive_insert_text(&mut app, &mut ime, "z".into(), NONE);
        drive_finish_key_down(&mut app, &mut ime, None);
        assert_eq!(app.ime_text().unwrap().info().value, "z");
    }
}
