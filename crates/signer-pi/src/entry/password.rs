//! Typing the device password with the joystick: a grid of every printable character, lower
//! case first, then upper case, digits and symbols.

use super::grid;
use crate::input::Button;
use zeroize::Zeroizing;

/// Every printable ASCII character but space, in the order the grid shows them.
pub const CHARSET: &str = "abcdefghijklmnopqrstuvwxyz\
ABCDEFGHIJKLMNOPQRSTUVWXYZ\
0123456789\
!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
/// The grid is eight characters wide.
pub const COLUMNS: usize = 8;
pub const MAX_PASSWORD: usize = 64;
/// What stands for a character typed before the last.
const HIDDEN: char = '*';

#[derive(Debug, PartialEq)]
pub enum PasswordOutcome {
    Continue,
    Done(Zeroizing<String>),
    /// B with nothing typed.
    Back,
}

pub struct PasswordEntry {
    typed: Zeroizing<String>,
    cursor: usize,
}

impl Default for PasswordEntry {
    /// Room for the longest password from the start, so the string never moves and leaves a
    /// copy behind that isn't wiped.
    fn default() -> Self {
        PasswordEntry {
            typed: Zeroizing::new(String::with_capacity(MAX_PASSWORD)),
            cursor: 0,
        }
    }
}

impl PasswordEntry {
    /// The highlighted character's place in [`CHARSET`].
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn len(&self) -> usize {
        self.typed.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.typed.is_empty()
    }

    /// What is typed, as shown: every character hidden but the last.
    pub fn masked(&self) -> String {
        let hidden = self.len().saturating_sub(1);
        let last = self.typed.chars().last();
        std::iter::repeat_n(HIDDEN, hidden).chain(last).collect()
    }

    pub fn on(&mut self, button: Button) -> PasswordOutcome {
        match button {
            Button::Press if self.len() < MAX_PASSWORD => {
                let c = CHARSET
                    .chars()
                    .nth(self.cursor)
                    .expect("the cursor is in the grid");
                self.typed.push(c);
            }
            Button::Press => {}
            Button::B if self.typed.pop().is_none() => return PasswordOutcome::Back,
            Button::B => {}
            Button::A if self.typed.is_empty() => {}
            Button::A => return PasswordOutcome::Done(std::mem::take(&mut self.typed)),
            arrow => self.cursor = grid::step(self.cursor, CHARSET.len(), COLUMNS, arrow),
        }
        PasswordOutcome::Continue
    }
}
