//! The user types the device password with the joystick, on a grid of every printable ASCII
//! character except the space. Lower case comes first, then upper case, digits and symbols.

use super::grid;
use crate::input::Button;
use zeroize::Zeroizing;

/// These are the printable ASCII characters except the space, in the order the grid shows them.
pub const CHARSET: &str = "abcdefghijklmnopqrstuvwxyz\
ABCDEFGHIJKLMNOPQRSTUVWXYZ\
0123456789\
!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
/// The grid is eight characters wide.
pub const COLUMNS: usize = 8;
/// This is the longest device password the grid takes, in characters.
pub const MAX_PASSWORD: usize = 64;
/// This is what the screen shows for each character typed before the last.
const HIDDEN: char = '*';

/// A `PasswordOutcome` says how a button press left the password entry.
#[derive(Debug, PartialEq)]
pub enum PasswordOutcome {
    /// The entry is still open.
    Continue,
    /// The user pressed A with a password typed, and this is the password.
    Done(Zeroizing<String>),
    /// The user pressed B with nothing typed.
    Back,
}

/// A `PasswordEntry` is a device password being typed on the grid.
pub struct PasswordEntry {
    typed: Zeroizing<String>,
    cursor: usize,
}

impl Default for PasswordEntry {
    /// The default entry has room for the longest password from the start, so the string never
    /// moves and leaves a copy behind that isn't wiped.
    fn default() -> Self {
        PasswordEntry {
            typed: Zeroizing::new(String::with_capacity(MAX_PASSWORD)),
            cursor: 0,
        }
    }
}

impl PasswordEntry {
    /// `cursor` returns the highlighted character's place in [`CHARSET`].
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// This is how many characters are typed.
    pub fn len(&self) -> usize {
        self.typed.chars().count()
    }

    /// This says whether nothing is typed.
    pub fn is_empty(&self) -> bool {
        self.typed.is_empty()
    }

    /// `masked` returns what is typed, as shown, with every character hidden but the last.
    pub fn masked(&self) -> String {
        let hidden = self.len().saturating_sub(1);
        let last = self.typed.chars().last();
        std::iter::repeat_n(HIDDEN, hidden).chain(last).collect()
    }

    /// `on` acts on one press. The joystick moves the highlight and pressing it in types the
    /// highlighted character. B deletes the last character, or goes back when nothing is typed,
    /// and A finishes.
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
