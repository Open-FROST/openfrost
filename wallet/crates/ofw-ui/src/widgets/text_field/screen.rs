//! Check an edit before the buffer, change handler or clipboard can observe it.
use super::{buffer::scalar_to_byte, TextField};
use crate::{wipe_string, Announcement, AppEffect, EventCx};
use ofw_secret::Secret;
use std::cell::Cell;

type Check = Result<(), &'static str>;

/// Checks the entire proposed field or one of its decoded forms.
/// Return a short, static message safe to display and speak.
pub type TextValidator = fn(&str) -> Result<(), &'static str>;

/// Decode one form of a proposed edit into wiped UTF-8 storage, or skip it.
pub type TextDecoder = fn(&str) -> Option<Secret>;

#[derive(Default)]
pub(super) struct Validation {
    check: Option<TextValidator>,
    decoders: &'static [TextDecoder],
    error: Option<&'static str>,
    pub(super) field_height: f32,
    pub(super) lines: Vec<String>,
    pending_event: Cell<Option<&'static str>>,
    pending_speech: Cell<Option<&'static str>>,
}

pub(super) struct Input(pub(super) String);

impl Drop for Input {
    fn drop(&mut self) {
        wipe_string(&mut self.0);
    }
}

impl TextField {
    /// `set_value` replaces the committed text, clears active preedit and moves the caret to the
    /// end. A refusal keeps the prior value and queues the reason for announcement.
    pub fn set_value(&mut self, value: impl Into<String>) {
        let value = Input(value.into());
        if !self.accept_value(&value.0) {
            return;
        }
        self.buf.set_text(&value.0);
        self.scroll_x = 0.0;
        let _ = self.bump_edit();
    }

    /// Install a validator. A prefilled value that fails the new check is wiped.
    pub fn with_validator(mut self, check: TextValidator) -> Self {
        self.validation.check = Some(check);
        self.recheck();
        self
    }

    /// Check each applicable decoding of the original text with the same validator.
    /// Only the original text can become the field value.
    pub fn with_decoders(mut self, decoders: &'static [TextDecoder]) -> Self {
        self.validation.decoders = decoders;
        self.recheck();
        self
    }

    fn recheck(&mut self) {
        if let Err(reason) = self.validation.validate(self.value()) {
            wipe_string(&mut self.buf.committed);
            self.buf.set_caret(0, false);
            self.refuse(reason);
        } else if self.has_preedit() {
            if let Err(reason) = self.validation.validate(&self.buf.composed_raw().0) {
                self.refuse(reason);
            }
        }
    }

    /// The last refusal, until an edit succeeds. Form errors are independent.
    pub fn validation_error(&self) -> Option<&'static str> {
        self.validation.error
    }

    pub(super) fn take_refusal(&mut self) -> Vec<AppEffect> {
        self.validation
            .pending_speech
            .take()
            .map(|reason| AppEffect::Announce(Announcement::assertive(reason)))
            .into_iter()
            .collect()
    }

    pub(super) fn take_refusal_event(&mut self) -> Vec<crate::A11yEvent> {
        self.validation
            .pending_event
            .take()
            .map(|reason| crate::A11yEvent::Announcement(Announcement::assertive(reason)))
            .into_iter()
            .collect()
    }

    fn refuse(&mut self, reason: &'static str) {
        if self.buf.preedit.take().is_some() {
            let _ = self.bump_edit();
        }
        self.committed_preedit = false;
        self.validation.error = Some(reason);
        self.validation.pending_speech.set(Some(reason));
        self.validation.pending_event.set(Some(reason));
    }

    fn accept(&mut self, result: Check) -> bool {
        if let Err(reason) = result {
            self.refuse(reason);
            return false;
        }
        self.validation.error = None;
        self.clear_pending_refusal();
        true
    }

    pub(crate) fn refusal_pending(&self) -> bool {
        self.validation.pending_speech.get().is_some()
    }

    pub(super) fn clear_pending_refusal(&self) {
        self.validation.pending_speech.set(None);
        self.validation.pending_event.set(None);
    }

    pub(super) fn change_limit(&mut self, max: usize) {
        // A refused truncation keeps the old value, but future edits still use the cap.
        self.buf.max_chars = max.min(super::buffer::HARD_MAX_CHARS);
        let end = scalar_to_byte(self.value(), self.buf.max_chars);
        if end < self.value().len() {
            if let Err(reason) = self.validation.validate(&self.value()[..end]) {
                self.refuse(reason);
                return;
            }
            self.buf.truncate(end);
        }
        self.buf.preedit = None;
    }

    pub(super) fn accept_value(&mut self, text: &str) -> bool {
        if self.empty_edit((0, self.buf.scalar_len()), text) {
            return true;
        }
        self.accept(
            self.validation
                .candidate("", (0, 0), text, self.buf.max_chars),
        )
    }

    pub(super) fn accept_range(&mut self, range: (usize, usize), text: &str) -> bool {
        self.empty_edit(range, text) || self.accept(self.check_composed(range, text))
    }

    fn check_composed(&self, range: (usize, usize), text: &str) -> Check {
        if self.has_preedit() && self.validation.check.is_some() {
            self.validation
                .candidate(&self.buf.composed_raw().0, range, text, self.buf.max_chars)
        } else {
            self.check_committed(range, text)
        }
    }

    fn check_committed(&self, range: (usize, usize), text: &str) -> Check {
        self.validation
            .candidate(self.value(), range, text, self.buf.max_chars)
    }

    // An explicit native mark first deletes its range and only then sets preedit.
    // Check both states before the driver dispatches the deletion.
    fn check_ime(&self, text: &str, range: Option<(usize, usize)>, marked: bool) -> Check {
        if let Some(range) = range {
            if marked {
                self.check_composed(range, "")?;
            }
            return self.check_composed(range, text);
        }
        if marked && text.is_empty() {
            return Ok(());
        }
        self.check_committed(self.buf.composition_range(), text)
    }

    pub(crate) fn refuse_ime(
        &mut self,
        text: &str,
        range: Option<(usize, usize)>,
        marked: bool,
    ) -> bool {
        if self.disabled || self.read_only {
            return false;
        }
        if let Err(reason) = self.check_ime(text, range, marked) {
            self.refuse(reason);
            return true;
        }
        false
    }

    fn empty_edit(&self, range: (usize, usize), text: &str) -> bool {
        text.is_empty()
            && !self.has_preedit()
            && (range.0 == range.1 || range.0 >= self.buf.scalar_len())
    }

    pub(super) fn accept_event(
        &mut self,
        cx: &mut EventCx,
        range: (usize, usize),
        text: &str,
        composed: bool,
    ) -> bool {
        if self.empty_edit(range, text) {
            return true;
        }
        let result = if composed {
            self.check_composed(range, text)
        } else {
            self.check_committed(range, text)
        };
        let had_error = self.validation_error().is_some();
        let accepted = self.accept(result);
        if !accepted {
            cx.refuse_edit(self);
        }
        if !accepted || had_error {
            cx.request_layout(self);
        }
        accepted
    }
}

impl Validation {
    fn validate(&self, text: &str) -> Check {
        let Some(check) = self.check else {
            return Ok(());
        };
        check(text)?;
        for decode in self.decoders {
            if let Some(decoded) = decode(text) {
                check(std::str::from_utf8(decoded.as_bytes()).map_err(|_| "Edit refused.")?)?;
            }
        }
        Ok(())
    }

    fn candidate(&self, base: &str, (a, b): (usize, usize), text: &str, cap: usize) -> Check {
        if self.check.is_none() {
            return Ok(());
        }
        let len = base.chars().count();
        let start = a.min(len);
        let end = b.min(len).max(start);
        let room = cap.saturating_sub(len - (end - start));
        let left = &base[..scalar_to_byte(base, start)];
        let right = &base[scalar_to_byte(base, end)..];
        let piece = &text[..scalar_to_byte(text, room)];
        // A short field must also refuse a forbidden paste that would otherwise be truncated.
        if piece.len() < text.len() {
            // Check the input budget before allocating the full splice.
            self.validate(text)?;
            if !left.is_empty() || !right.is_empty() {
                self.splice(left, text, right)?;
            }
        }
        self.splice(left, piece, right)
    }

    fn splice(&self, left: &str, piece: &str, right: &str) -> Check {
        if left.is_empty() && right.is_empty() {
            return self.validate(piece);
        }
        let mut candidate = Secret::with_capacity(left.len() + piece.len() + right.len());
        for part in [left, piece, right] {
            candidate
                .push_bytes(part.as_bytes())
                .map_err(|_| "Edit refused.")?;
        }
        self.validate(std::str::from_utf8(candidate.as_bytes()).map_err(|_| "Edit refused.")?)
    }
}
