use super::{buffer::scalar_to_byte, TextField};
use crate::{Event, Key};
use ofw_secret::Secret;
type Screen = fn(&str) -> Result<(), &'static str>;
impl TextField {
    pub(crate) fn check_event(
        &self,
        event: &Event,
        text: &str,
        screen: Screen,
    ) -> Result<(), &'static str> {
        let (a, b) = self.buf.committed_selection();
        let range = match event {
            Event::ImeReplace { range, .. } => return self.check_range(*range, text, screen),
            Event::ImeCommit(_) | Event::ImePreedit { .. } => {
                self.buf.preedit.as_ref().map_or((a, b), |p| p.replace)
            }
            Event::Key {
                key: Key::Backspace,
                ..
            } if a == b => (a.saturating_sub(1), b),
            Event::Key {
                key: Key::Delete, ..
            } if a == b => (a, b.saturating_add(1)),
            Event::Key {
                key: Key::Char('x'),
                mods,
                ..
            } if !mods.cmd && !mods.ctrl => return Ok(()),
            _ => (a, b),
        };
        self.check_candidate(&self.buf.committed, range, text, screen)
    }
    pub(crate) fn check_range(
        &self,
        range: (usize, usize),
        text: &str,
        screen: Screen,
    ) -> Result<(), &'static str> {
        self.check_candidate(&self.buf.composed_raw(), range, text, screen)
    }
    fn check_candidate(
        &self,
        base: &str,
        (a, b): (usize, usize),
        text: &str,
        screen: Screen,
    ) -> Result<(), &'static str> {
        let len = base.chars().count();
        let start = a.min(len);
        let end = b.min(len).max(start);
        let room = self.buf.max_chars.saturating_sub(len - (end - start));
        let left = &base[..scalar_to_byte(base, start)];
        let right = &base[scalar_to_byte(base, end)..];
        let piece = &text[..scalar_to_byte(text, room)];
        let mut candidate = Secret::with_capacity(left.len() + piece.len() + right.len());
        for part in [left, piece, right] {
            candidate
                .push_bytes(part.as_bytes())
                .map_err(|_| "Edit refused.")?;
        }
        screen(std::str::from_utf8(candidate.as_bytes()).map_err(|_| "Edit refused.")?)
    }
}
