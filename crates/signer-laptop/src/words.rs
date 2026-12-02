//! This module holds a backup as the user enters it, with a share number and 25 words. Each
//! word is completed from the backup word list.

use frost_backup::bip39_words::{is_valid_bip39_word, words_with_prefix};
use frost_backup::{ShareBackup, ShareBackupError, NUM_WORDS};
use zeroize::{Zeroize, Zeroizing};

/// This is how many completions show under the word being typed.
pub const MAX_SUGGESTIONS: usize = 6;

/// A `BackupEntry` is a backup the user is still typing.
#[derive(Clone, Debug, Default)]
pub struct BackupEntry {
    /// This is the share number, as typed.
    pub share_number: String,
    /// These are the 25 words, as typed.
    pub words: [String; NUM_WORDS],
}

/// `WordState` is the progress of one typed word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordState {
    /// Nothing is typed yet.
    Empty,
    /// The typed letters start one or more words in the list.
    Typing,
    /// The typed letters are a word in the list.
    Known,
    /// The typed letters are neither a word in the list nor the start of a listed word.
    Unknown,
}

impl BackupEntry {
    /// `state` gives the progress of the word at place `word`.
    pub fn state(&self, word: usize) -> WordState {
        let typed = self.typed(word);
        if typed.is_empty() {
            WordState::Empty
        } else if is_valid_bip39_word(&typed) {
            WordState::Known
        } else if words_with_prefix(&typed).is_empty() {
            WordState::Unknown
        } else {
            WordState::Typing
        }
    }

    /// `suggestions` returns the words from the list that start with what is typed, at most
    /// [`MAX_SUGGESTIONS`].
    pub fn suggestions(&self, word: usize) -> &'static [&'static str] {
        let typed = self.typed(word);
        if typed.is_empty() {
            return &[];
        }
        let matches = words_with_prefix(&typed);
        &matches[..matches.len().min(MAX_SUGGESTIONS)]
    }

    /// `pick` replaces the word at place `word` with `choice`, a completion the user picked.
    pub fn pick(&mut self, word: usize, choice: &str) {
        self.words[word].zeroize();
        self.words[word].push_str(choice);
    }

    /// `is_complete` says whether the share number and every word are entered.
    pub fn is_complete(&self) -> bool {
        self.share_index().is_some()
            && (0..NUM_WORDS).all(|word| self.state(word) == WordState::Known)
    }

    /// `backup` returns the backup, or what is wrong with it, in words that tell the user what to
    /// fix.
    pub fn backup(&self) -> Result<ShareBackup, String> {
        let index = self.share_index().ok_or(SHARE_NUMBER)?;
        let typed: Vec<Zeroizing<String>> = (0..NUM_WORDS).map(|word| self.typed(word)).collect();
        let words: [&str; NUM_WORDS] = core::array::from_fn(|word| typed[word].as_str());
        ShareBackup::from_words(index, words).map_err(explain)
    }

    /// `clear` forgets everything typed.
    pub fn clear(&mut self) {
        self.share_number.zeroize();
        self.words.iter_mut().for_each(Zeroize::zeroize);
    }

    fn share_index(&self) -> Option<u32> {
        self.share_number
            .trim()
            .trim_start_matches('#')
            .parse()
            .ok()
    }

    /// `typed` returns the word in the list's spelling. It is a copy of a secret, so it is wiped
    /// once used.
    fn typed(&self, word: usize) -> Zeroizing<String> {
        Zeroizing::new(self.words[word].trim().to_uppercase())
    }
}

const SHARE_NUMBER: &str = "The share number is the number written with the words, such as 1.";

fn explain(error: ShareBackupError) -> String {
    match error {
        ShareBackupError::InvalidBip39Word { word_index, .. } => {
            format!("Word {} isn't a backup word.", word_index + 1)
        }
        ShareBackupError::ShareIndexParseError => SHARE_NUMBER.into(),
        _ => "These words and share number don't make a backup. Check the share number and each word.".into(),
    }
}
