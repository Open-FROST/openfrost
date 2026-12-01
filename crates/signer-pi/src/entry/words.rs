//! Entering a backup with the joystick: its share number, then 25 words picked letter by letter
//! from `frost_backup`'s word list, then a review of every word before it is used.
//!
//! Only letters that lead to a word are offered, and once a few words are left they are offered
//! whole, so no word takes more than four letters.

use super::grid;
use crate::input::Button;
use frost_backup::bip39_words::{
    get_valid_next_letters, word_to_index, words_with_prefix, BIP39_WORDS,
};
use frost_backup::{ShareBackup, NUM_WORDS};
use zeroize::Zeroizing;

/// Once this few words start with what is typed, they are offered whole.
pub const MAX_WORD_CHOICES: usize = 6;
/// Letters are offered six to a row.
pub const LETTER_COLUMNS: usize = 6;
/// The longest word in the list.
const MAX_WORD_LEN: usize = 8;
/// The review's lines: the share number, then each word.
pub const REVIEW_LINES: usize = NUM_WORDS + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Letter(char),
    Word(&'static str),
}

/// What can follow `prefix`: the words themselves once few enough are left; or else the letters
/// that lead on, after `prefix` itself if it is a word.
pub fn choices(prefix: &str) -> Vec<Choice> {
    let words = words_with_prefix(prefix);
    if words.len() <= MAX_WORD_CHOICES {
        return words.iter().map(|word| Choice::Word(word)).collect();
    }
    let whole = words.first().filter(|word| **word == prefix);
    let letters = get_valid_next_letters(prefix);
    let letters = letters.iter_valid().map(Choice::Letter).collect::<Vec<_>>();
    whole
        .map(|word| Choice::Word(word))
        .into_iter()
        .chain(letters)
        .collect()
}

/// How the choices are laid out: a grid of letters, or a list of words.
pub fn columns(choices: &[Choice]) -> usize {
    match choices.iter().any(|c| matches!(c, Choice::Letter(_))) {
        true => LETTER_COLUMNS,
        false => 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Index,
    Word(usize),
    Review,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Continue,
    Done(ShareBackup),
    Cancel,
}

pub struct BackupEntry {
    stage: Stage,
    index: u32,
    /// The words so far, as places in the word list: a backup, so wiped when the entry goes.
    words: Zeroizing<[Option<u16>; NUM_WORDS]>,
    prefix: Zeroizing<String>,
    /// The highlighted choice.
    cursor: usize,
    /// The highlighted line of the review.
    review_line: usize,
    /// Changing one line of the review: back to the review after.
    from_review: bool,
    /// The words were checked and aren't a backup.
    invalid: bool,
}

impl Default for BackupEntry {
    fn default() -> Self {
        Self::new()
    }
}

impl BackupEntry {
    pub fn new() -> Self {
        BackupEntry {
            stage: Stage::Index,
            index: 1,
            words: Zeroizing::new([None; NUM_WORDS]),
            prefix: Zeroizing::new(String::with_capacity(MAX_WORD_LEN)),
            cursor: 0,
            review_line: 0,
            from_review: false,
            invalid: false,
        }
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }
    pub fn index(&self) -> u32 {
        self.index
    }
    pub fn words(&self) -> [Option<&'static str>; NUM_WORDS] {
        self.words
            .map(|word| word.map(|i| BIP39_WORDS[usize::from(i)]))
    }
    pub fn prefix(&self) -> &str {
        &self.prefix
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn review_line(&self) -> usize {
        self.review_line
    }
    pub fn invalid(&self) -> bool {
        self.invalid
    }
    pub fn choices(&self) -> Vec<Choice> {
        choices(&self.prefix)
    }

    pub fn on(&mut self, button: Button) -> Outcome {
        match self.stage {
            Stage::Index => return self.on_index(button),
            Stage::Word(i) => self.on_word(i, button),
            Stage::Review => return self.on_review(button),
        }
        Outcome::Continue
    }

    fn on_index(&mut self, button: Button) -> Outcome {
        match button {
            Button::Up => self.set_index(self.index.saturating_add(1)),
            Button::Down => self.set_index(self.index.saturating_sub(1)),
            Button::Press | Button::A if self.from_review => self.go(Stage::Review),
            Button::Press | Button::A => self.go(Stage::Word(0)),
            Button::B if self.from_review => self.go(Stage::Review),
            Button::B => return Outcome::Cancel,
            _ => {}
        }
        Outcome::Continue
    }

    fn on_word(&mut self, i: usize, button: Button) {
        let choices = self.choices();
        match button {
            Button::Press => match choices.get(self.cursor) {
                Some(Choice::Letter(letter)) => {
                    self.prefix.push(*letter);
                    self.cursor = 0;
                }
                Some(Choice::Word(word)) => self.take_word(i, word),
                None => {}
            },
            Button::B => self.back_from_word(i),
            Button::A => {}
            arrow => self.cursor = grid::step(self.cursor, choices.len(), columns(&choices), arrow),
        }
    }

    fn on_review(&mut self, button: Button) -> Outcome {
        match button {
            Button::Up => self.review_line = (self.review_line + REVIEW_LINES - 1) % REVIEW_LINES,
            Button::Down => self.review_line = (self.review_line + 1) % REVIEW_LINES,
            Button::Press => {
                self.from_review = true;
                match self.review_line {
                    0 => self.go(Stage::Index),
                    line => self.go(Stage::Word(line - 1)),
                }
            }
            Button::A => return self.submit(),
            Button::B => {
                self.words[NUM_WORDS - 1] = None;
                self.go(Stage::Word(NUM_WORDS - 1));
            }
            _ => {}
        }
        Outcome::Continue
    }

    fn set_index(&mut self, index: u32) {
        self.index = index;
        self.invalid = false;
    }

    fn take_word(&mut self, i: usize, word: &'static str) {
        self.words[i] = word_to_index(word).map(|i| i as u16);
        self.invalid = false;
        let last = i + 1 == NUM_WORDS;
        match self.from_review || last {
            true => self.go(Stage::Review),
            false => self.go(Stage::Word(i + 1)),
        }
    }

    /// Back a letter, or else back to the word before, which is cleared to be picked again.
    fn back_from_word(&mut self, i: usize) {
        if self.prefix.pop().is_some() {
            self.cursor = 0;
        } else if self.from_review {
            self.go(Stage::Review);
        } else if i == 0 {
            self.go(Stage::Index);
        } else {
            self.words[i - 1] = None;
            self.go(Stage::Word(i - 1));
        }
    }

    fn go(&mut self, stage: Stage) {
        if stage == Stage::Review {
            self.from_review = false;
        }
        self.stage = stage;
        self.prefix.clear();
        self.cursor = 0;
    }

    /// The backup, if the words make one. Their checksum catches a wrong word.
    fn submit(&mut self) -> Outcome {
        let words = self.words().map(|word| word.unwrap_or_default());
        match ShareBackup::from_words(self.index, words) {
            Ok(backup) => Outcome::Done(backup),
            Err(_) => {
                self.invalid = true;
                Outcome::Continue
            }
        }
    }
}
