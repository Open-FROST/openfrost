//! Prompts in the terminal, answered by typing. Every screen starts with the development banner.

use signer_core::ui::{
    AddressSummary, Answer, BackupWords, KeygenSummary, Ours, OutputSummary, RestoredSummary,
    SignSummary, SignerUi, APP_TOO_OLD,
};
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

pub const BANNER: &str = "Development signer — not for real funds";
const YES: &str = "yes";
const NO: &str = "no";

/// Lines the user types, shared by every `TerminalUi` the program makes.
#[derive(Clone)]
pub struct Lines(Arc<Mutex<Receiver<String>>>);

impl Lines {
    /// A sender to type with, and the lines it types.
    pub fn channel() -> (Sender<String>, Lines) {
        let (sender, receiver) = mpsc::channel();
        (sender, Lines(Arc::new(Mutex::new(receiver))))
    }

    /// The lines typed on standard input, read on a thread of their own so the signer never
    /// stops listening to the app while it waits for the user.
    pub fn stdin() -> Lines {
        let (sender, lines) = Lines::channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        lines
    }

    /// The next line, if one is waiting.
    fn next(&self) -> Option<String> {
        self.0.lock().ok()?.try_recv().ok()
    }

    /// Waits for the next line. `None` once input has ended.
    pub fn wait(&self) -> Option<String> {
        self.0.lock().ok()?.recv().ok()
    }
}

/// What the prompt on screen takes as an answer.
#[derive(Clone, Copy, PartialEq)]
enum Expecting {
    Nothing,
    YesOrNo,
    /// Any line closes it.
    Enter,
    Words,
}

pub struct TerminalUi<W> {
    lines: Lines,
    out: W,
    expecting: Expecting,
    /// The idle screen is up.
    idle: bool,
}

impl<W: Write> TerminalUi<W> {
    pub fn new(lines: Lines, out: W) -> Self {
        TerminalUi {
            lines,
            out,
            expecting: Expecting::Nothing,
            idle: false,
        }
    }

    /// A new screen. Lines typed before it appeared are dropped, so typing ahead can never
    /// answer a prompt the user hasn't read.
    fn screen(&mut self, text: &str, expecting: Expecting) {
        while self.lines.next().is_some() {}
        self.expecting = expecting;
        self.idle = false;
        let hint = match expecting {
            Expecting::Nothing => "",
            Expecting::YesOrNo => "\nType yes or no.",
            Expecting::Enter => "\nPress Enter when done.",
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
            "New key \"{}\", {} of {}.\nDoes this code match the app and every other signer?\n\n    {}",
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
            "Receive address #{}. Check it matches the app:\n\n    {}",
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
            "Backup #{index}. Write it down, then type yes.\n\n{}",
            words.join("\n")
        );
        self.screen(&text, Expecting::YesOrNo);
    }

    fn check_backup(&mut self, key_name: &str) {
        let text = format!("Check your backup of \"{}\": enter it.", inert(key_name));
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
            "Enter the backup to restore a share from.",
            Expecting::Words,
        );
    }

    fn backup_saved(&mut self, restored: &RestoredSummary) {
        let key = inert(restored.key_name.as_deref().unwrap_or("a key"));
        let text = format!("Restored share #{} of \"{key}\".", restored.share_index);
        self.screen(&text, Expecting::Nothing);
    }

    fn confirm_erase(&mut self) {
        let text = "Erase everything on this signer? Its shares are gone for good unless you have \
                    their backups.";
        self.screen(text, Expecting::YesOrNo);
    }

    fn dismiss(&mut self) {
        if !self.idle {
            self.screen("Ready.", Expecting::Nothing);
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
            format!("Sign Nostr event {id}?\n\nThe app says it reads (the signer can't check):\n\n    {content}")
        }
        SignSummary::Bitcoin {
            network,
            outputs,
            fee,
            fee_rate_sats_per_vbyte,
        } => {
            let lines: Vec<String> = outputs.iter().map(output).collect();
            let rate =
                fee_rate_sats_per_vbyte.map_or(String::new(), |r| format!(" ({r:.1} sat/vB)"));
            format!(
                "Sign this {} transaction?\n\n{}\n    fee {} sat{rate}",
                inert(network),
                lines.join("\n"),
                fee.to_sat()
            )
        }
    }
}

fn output(output: &OutputSummary) -> String {
    let whose = match output.ours {
        None => "pay",
        Some(Ours::Change) => "change back to this wallet,",
        Some(Ours::Receive) => "back to this wallet,",
    };
    let sats = output.amount.to_sat();
    format!("    {whose} {sats} sat to {}", inert(&output.destination))
}

/// Text from the app, made safe to print: no control characters, which could move the cursor,
/// hide text or start new lines, and no invisible marks that reorder or hide characters.
fn inert(text: &str) -> String {
    text.chars()
        .map(|c| match c.is_control() || is_invisible_format(c) {
            true => '\u{FFFD}',
            false => c,
        })
        .collect()
}

/// Zero-width and bidirectional formatting characters.
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}
