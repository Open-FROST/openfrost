//! This module shows backup words, and lets the user enter them with completion from the word
//! list.

use super::{choice, choice_if, forget_text, layout, problem, Reply, GAP};
use crate::words::{BackupEntry, WordState};
use eframe::egui::{self, Id, Key, Label, Modifiers, RichText, TextEdit, Ui};
use frost_backup::NUM_WORDS;
use signer_core::ui::{Answer, BackupWords};

/// This is how many words go in a row, shown or typed.
const COLUMNS: usize = 5;
/// This is the length of the longest word in the list.
const MAX_WORD_LEN: usize = 8;
const WORD_WIDTH: f32 = 84.0;
const SHARE_NUMBER_WIDTH: f32 = 60.0;
const SHARE_NUMBER_LEN: usize = 5;

/// `show` shows the backup, and the user writes down its words.
pub fn show(ui: &mut Ui, backup: &BackupWords, armed: bool) -> Option<Reply> {
    let index = u16::try_from(backup.index()).map_or_else(|_| "?".into(), |i| i.to_string());
    let words = backup.to_words();
    let body = |ui: &mut Ui| {
        ui.label(
            "Write down the share number and all 25 words, in order. Keep them somewhere safe.",
        );
        ui.add_space(GAP);
        ui.label(RichText::new(format!("Share #{index}")).strong().size(20.0));
        egui::Grid::new("backup words")
            .num_columns(COLUMNS)
            .show(ui, |ui| {
                for (i, word) in words.iter().enumerate() {
                    let text = RichText::new(format!("{:>2}. {word}", i + 1)).monospace();
                    // Not selectable, so the words never reach a clipboard.
                    ui.add(Label::new(text).selectable(false));
                    if (i + 1) % COLUMNS == 0 {
                        ui.end_row();
                    }
                }
            });
    };
    layout(ui, "Write down the backup", body, |ui, ()| {
        choice(ui, armed, "I've written down the backup")
    })
}

/// A `WordPicker` holds a backup being typed, the word last in focus, and why the last try didn't
/// decode.
#[derive(Default)]
pub struct WordPicker {
    /// This is the backup typed so far.
    pub entry: BackupEntry,
    focus: Option<usize>,
    problem: Option<String>,
}

impl WordPicker {
    /// `show` draws the share number, the 25 words and the completions for the word in focus. The
    /// acting button works once every word is in, and the words go to the session only if they
    /// decode.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        number: u64,
        title: &str,
        act: &str,
        armed: bool,
    ) -> Option<Reply> {
        let body = |ui: &mut Ui| {
            self.share_number(ui, number);
            self.words(ui, number);
            self.suggestions(ui, number);
            if let Some(why) = &self.problem {
                problem(ui, why);
            }
            self.entry.is_complete()
        };
        let reply = layout(ui, title, body, |ui, complete| {
            choice_if(ui, armed, complete, act)
        });
        match reply {
            Some(Reply::Answer(Answer::Confirm)) => self.decoded(),
            other => other,
        }
    }

    /// `clear` forgets the words typed on screen `number`, and egui's copies of those words.
    pub fn clear(&mut self, ui: &Ui, number: u64) {
        self.entry.clear();
        self.focus = None;
        self.problem = None;
        forget_text(ui, share_field(number));
        (0..NUM_WORDS).for_each(|word| forget_text(ui, word_field(number, word)));
    }

    fn decoded(&mut self) -> Option<Reply> {
        match self.entry.backup() {
            Ok(backup) => Some(Reply::Answer(Answer::Words(backup))),
            Err(why) => {
                self.problem = Some(why);
                None
            }
        }
    }

    fn share_number(&mut self, ui: &mut Ui, number: u64) {
        ui.horizontal(|ui| {
            let label = ui.label("Share number");
            let field = TextEdit::singleline(&mut self.entry.share_number)
                .id(share_field(number))
                .char_limit(SHARE_NUMBER_LEN)
                .desired_width(SHARE_NUMBER_WIDTH);
            ui.add(field).labelled_by(label.id);
        });
        ui.add_space(GAP);
    }

    fn words(&mut self, ui: &mut Ui, number: u64) {
        egui::Grid::new("typed words")
            .num_columns(COLUMNS)
            .show(ui, |ui| {
                for word in 0..NUM_WORDS {
                    ui.vertical(|ui| self.word(ui, number, word));
                    if (word + 1) % COLUMNS == 0 {
                        ui.end_row();
                    }
                }
            });
    }

    fn word(&mut self, ui: &mut Ui, number: u64, word: usize) {
        let label = ui.small(format!("Word {}", word + 1));
        let colour = match self.entry.state(word) {
            WordState::Unknown => ui.visuals().error_fg_color,
            _ => ui.visuals().text_color(),
        };
        let field = TextEdit::singleline(&mut self.entry.words[word])
            .id(word_field(number, word))
            .char_limit(MAX_WORD_LEN)
            .desired_width(WORD_WIDTH)
            .text_color(colour);
        let response = ui.add(field).labelled_by(label.id);
        if response.has_focus() {
            self.focus = Some(word);
        }
        if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
            self.complete(ui, number, word);
        }
    }

    /// `complete` handles Enter on a word. It takes the only completion, then moves on to the next
    /// word.
    fn complete(&mut self, ui: &Ui, number: u64, word: usize) {
        if let [only] = self.entry.suggestions(word) {
            self.entry.pick(word, only);
        }
        if self.entry.state(word) == WordState::Known && word + 1 < NUM_WORDS {
            // This consumes the Enter press, so the next word, focused in this same frame, never
            // sees the press.
            ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
            ui.memory_mut(|memory| memory.request_focus(word_field(number, word + 1)));
        }
    }

    fn suggestions(&mut self, ui: &mut Ui, number: u64) {
        let Some(word) = self.focus else {
            return;
        };
        ui.add_space(GAP);
        ui.horizontal_wrapped(|ui| {
            for suggestion in self.entry.suggestions(word) {
                if ui.button(*suggestion).clicked() {
                    self.entry.pick(word, suggestion);
                    let next = (word + 1).min(NUM_WORDS - 1);
                    ui.memory_mut(|memory| memory.request_focus(word_field(number, next)));
                }
            }
        });
    }
}

fn share_field(number: u64) -> Id {
    Id::unique(("share number", number))
}

fn word_field(number: u64, word: usize) -> Id {
    Id::unique(("backup word", number, word))
}
