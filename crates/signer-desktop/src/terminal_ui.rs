//! This module shows prompts in the terminal, which the user answers by typing. Every screen
//! starts with the development banner.

pub use crate::lines::Lines;
use signer_core::ui::{
    AddressSummary, Answer, BackupWords, KeygenSummary, Ours, OutputSummary, RestoredSummary,
    SignSummary, SignerUi, APP_TOO_OLD,
};
use std::io::Write;

/// This is the banner over every screen, which warns that the signer is for development only.
pub const BANNER: &str = "This is a development signer. Never use it for real funds.";
const YES: &str = "yes";
const NO: &str = "no";

/// `Expecting` says what the prompt on screen takes as an answer.
#[derive(Clone, Copy, PartialEq)]
enum Expecting {
    Nothing,
    YesOrNo,
    /// Any line closes the prompt.
    Enter,
    Words,
}

/// `TerminalUi` is the [`SignerUi`] for a terminal. It prints each prompt to `out` and takes the
/// user's answers from typed lines.
pub struct TerminalUi<W> {
    lines: Lines,
    out: W,
    expecting: Expecting,
    /// This is true while the idle screen is showing.
    idle: bool,
}

impl<W: Write> TerminalUi<W> {
    /// `new` makes a screen that prints to `out` and reads answers from `lines`.
    pub fn new(lines: Lines, out: W) -> Self {
        TerminalUi {
            lines,
            out,
            expecting: Expecting::Nothing,
            idle: false,
        }
    }

    /// `screen` puts up a new screen. Lines typed before it appeared are dropped, so typing ahead
    /// can never answer a prompt the user hasn't read.
    fn screen(&mut self, text: &str, expecting: Expecting) {
        self.lines.discard();
        self.expecting = expecting;
        self.idle = false;
        let hint = match expecting {
            Expecting::Nothing => "",
            Expecting::YesOrNo => "\nType yes or no.",
            Expecting::Enter => "\nPress Enter to finish.",
            Expecting::Words => "\nType the backup as #<index> and its 25 words, or no to stop.",
        };
        let _ = writeln!(self.out, "\n=== {BANNER} ===\n{text}{hint}");
        let _ = self.out.flush();
    }

    fn say(&mut self, text: &str) {
        let _ = writeln!(self.out, "{text}");
        let _ = self.out.flush();
    }

    fn answer(&mut self, line: &str) -> Option<Answer> {
        match (self.expecting, line) {
            (Expecting::Nothing, _) => None,
            (Expecting::Enter, _) => Some(Answer::Confirm),
            (Expecting::YesOrNo | Expecting::Words, NO) => Some(Answer::Cancel),
            (Expecting::YesOrNo, YES) => Some(Answer::Confirm),
            (Expecting::YesOrNo, _) => {
                self.say("Type yes or no.");
                None
            }
            (Expecting::Words, words) => match words.parse::<BackupWords>() {
                Ok(backup) => Some(Answer::Words(backup)),
                Err(e) => {
                    self.say(&format!(
                        "Those words aren't a backup: {e}. Try again, or type no."
                    ));
                    None
                }
            },
        }
    }
}

impl<W: Write> SignerUi for TerminalUi<W> {
    fn name_preview(&mut self, name: &str) {
        self.screen(
            &format!("The app is naming this signer: {}", inert(name)),
            Expecting::Nothing,
        );
    }

    fn keygen_check(&mut self, check: &KeygenSummary) {
        let text = format!(
            "The new key is \"{}\", and {} of its {} signers must sign.\nDoes this code match the app and every other signer?\n\n    {}",
            inert(&check.key_name),
            check.threshold,
            check.signers,
            inert(&check.check_code)
        );
        self.screen(&text, Expecting::YesOrNo);
    }

    fn sign(&mut self, task: &SignSummary) {
        self.screen(&describe(task), Expecting::YesOrNo);
    }

    fn verify_address(&mut self, address: &AddressSummary) {
        let text = format!(
            "This is receive address #{}. Check that it matches the app.\n\n    {}",
            address.index,
            inert(&address.address)
        );
        self.screen(&text, Expecting::Enter);
    }

    fn reveal_backup(&mut self, key_name: &str) {
        let text = format!(
            "Show the backup words for \"{}\"? Anyone who sees them can take this share.",
            inert(key_name)
        );
        self.screen(&text, Expecting::YesOrNo);
    }

    fn show_backup(&mut self, backup: &BackupWords) {
        let words: Vec<String> = (backup.to_words().iter().enumerate())
            .map(|(i, word)| format!("{:>2}. {word}", i + 1))
            .collect();
        let index = u16::try_from(backup.index()).map_or("?".into(), |i| i.to_string());
        let text = format!(
            "This is backup #{index}. Write it down, then type yes.\n\n{}",
            words.join("\n")
        );
        self.screen(&text, Expecting::YesOrNo);
    }

    fn check_backup(&mut self, key_name: &str) {
        let text = format!(
            "Enter your backup of \"{}\" to check it against this share.",
            inert(key_name)
        );
        self.screen(&text, Expecting::Words);
    }

    fn backup_checked(&mut self, matches: bool) {
        let text = match matches {
            true => "The backup matches this share.",
            false => "That backup doesn't match this share.",
        };
        self.screen(text, Expecting::Nothing);
    }

    fn enter_backup(&mut self) {
        self.screen(
            "Enter the backup of the share to restore.",
            Expecting::Words,
        );
    }

    fn backup_saved(&mut self, restored: &RestoredSummary) {
        let key = inert(restored.key_name.as_deref().unwrap_or("a key"));
        let text = format!(
            "This signer now holds share #{} of \"{key}\".",
            restored.share_index
        );
        self.screen(&text, Expecting::Nothing);
    }

    fn confirm_erase(&mut self) {
        let text = "Erase everything on this signer? Its shares are gone for good unless you have \
                    their backups.";
        self.screen(text, Expecting::YesOrNo);
    }

    fn dismiss(&mut self) {
        if !self.idle {
            self.screen("The signer is ready.", Expecting::Nothing);
            self.idle = true;
        }
    }

    fn app_too_old(&mut self) {
        self.screen(APP_TOO_OLD, Expecting::Nothing);
    }

    fn poll(&mut self) -> Option<Answer> {
        let line = self.lines.next()?;
        let answer = self.answer(line.trim())?;
        self.expecting = Expecting::Nothing;
        Some(answer)
    }
}

fn describe(task: &SignSummary) -> String {
    match task {
        SignSummary::Test { message } => {
            format!("Sign this test message?\n\n    {}", inert(message))
        }
        SignSummary::Nostr { event_id, content } => {
            let (id, content) = (inert(event_id), inert(content));
            format!("Sign Nostr event {id}?\n\nThe app says the event reads as below, and the signer can't check it.\n\n    {content}")
        }
        SignSummary::Bitcoin {
            network,
            outputs,
            fee,
            fee_rate_sats_per_vbyte,
        } => {
            let lines: Vec<String> = outputs
                .iter()
                .enumerate()
                .map(|(i, out)| output(i + 1, out))
                .collect();
            let rate =
                fee_rate_sats_per_vbyte.map_or(String::new(), |r| format!(" ({r:.1} sat/vB)"));
            format!(
                "Sign this {} transaction?\n\n{}\n    The fee is {} sat{rate}.",
                inert(network),
                lines.join("\n"),
                fee.to_sat()
            )
        }
    }
}

/// `output` describes output `number` as a sentence, with its destination on the next line.
fn output(number: usize, output: &OutputSummary) -> String {
    let sats = output.amount.to_sat();
    let sends = match output.ours {
        None => format!("Output {number} sends {sats} sat to this address."),
        Some(Ours::Change) => {
            format!("Output {number} sends {sats} sat back to this wallet, as change.")
        }
        Some(Ours::Receive) => format!("Output {number} sends {sats} sat to this wallet."),
    };
    format!("    {sends}\n        {}", inert(&output.destination))
}

/// `inert` makes text from the app safe to print. It replaces control characters, which could
/// move the cursor, hide text or start new lines, and invisible marks that reorder or hide
/// characters.
fn inert(text: &str) -> String {
    text.chars()
        .map(|c| match c.is_control() || is_invisible_format(c) {
            true => '\u{FFFD}',
            false => c,
        })
        .collect()
}

/// `is_invisible_format` says whether `c` is a zero-width or bidirectional formatting character.
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}
