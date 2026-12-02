//! This module draws the session's prompts, which say what the signer is about to do and take
//! the user's answer. Each prompt arms itself [`ARM_DELAY`] after it first shows, and its buttons
//! and fields are its own, so nothing meant for an earlier screen can answer the prompt.

use super::backup::{self, WordPicker};
use super::{boxed, choice, choice_if, forget_text, layout, only, warning, Reply, ARM_DELAY, GAP};
use crate::prompts::{Prompts, Screen, Shown};
use crate::text::{amount, destination, grouped, inert};
use eframe::egui::{self, Id, RichText, TextEdit, Ui};
use signer_core::ui::{
    AddressSummary, Answer, KeygenSummary, Ours, OutputSummary, RestoredSummary, SignSummary,
    APP_TOO_OLD,
};
use std::time::Duration;
use zeroize::Zeroize;

/// This is how a signing request names Bitcoin's main network.
const MAINNET: &str = "bitcoin";
/// This is the word a user types to erase a signer that has no name yet.
const ERASE_WORD: &str = "erase";
const CHECK_CODE_SIZE: f32 = 32.0;

/// `PromptView` draws the prompt that is up, and keeps what it needs between frames. It keeps when
/// the prompt first showed, the backup words typed so far, and the name typed to confirm an erase.
#[derive(Default)]
pub struct PromptView {
    seen: Option<Seen>,
    picker: WordPicker,
    erase_typed: String,
}

/// `Seen` records the screen on show, and when it first showed, in the window's time.
struct Seen {
    number: u64,
    since: f64,
}

impl PromptView {
    /// `show` draws the screen `prompts` has up, unless it is home, and hands back the user's
    /// answer. It returns whether it drew a prompt. `signer_name` is the name typed to confirm an
    /// erase.
    pub fn show(&mut self, ui: &mut Ui, prompts: &Prompts, signer_name: Option<&str>) -> bool {
        let shown = prompts.shown();
        if shown.screen == Screen::Home {
            self.forget(ui);
            return false;
        }
        let armed = self.armed(ui, &shown);
        let number = shown.number;
        let reply = ui.push_id(number, |ui| self.draw(ui, &shown, armed, signer_name));
        match reply.inner {
            Some(Reply::Answer(answer)) => _ = prompts.answer(number, answer),
            Some(Reply::Close) => prompts.close(number),
            None => {}
        }
        true
    }

    fn armed(&mut self, ui: &Ui, shown: &Shown) -> bool {
        let now = ui.input(|input| input.time);
        if self
            .seen
            .as_ref()
            .is_none_or(|seen| seen.number != shown.number)
        {
            self.forget(ui);
            self.seen = Some(Seen {
                number: shown.number,
                since: now,
            });
        }
        let since = self.seen.as_ref().map_or(now, |seen| seen.since);
        let left = ARM_DELAY.as_secs_f64() - (now - since);
        if left > 0.0 {
            ui.request_repaint_after(Duration::from_secs_f64(left));
        }
        left <= 0.0 && !shown.answered
    }

    /// `forget` drops what the last prompt left behind, which is typed words, focus, and egui's
    /// copies of the words.
    fn forget(&mut self, ui: &Ui) {
        let Some(seen) = self.seen.take() else {
            return;
        };
        self.picker.clear(ui, seen.number);
        self.erase_typed.zeroize();
        forget_text(ui, erase_field(seen.number));
        ui.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        shown: &Shown,
        armed: bool,
        name: Option<&str>,
    ) -> Option<Reply> {
        let number = shown.number;
        match &shown.screen {
            Screen::Home => None,
            Screen::KeygenCheck(check) => keygen(ui, check, armed),
            Screen::Sign(task) => sign(ui, task, armed),
            Screen::VerifyAddress(address) => verify_address(ui, address, armed),
            Screen::RevealBackup(key) => reveal_backup(ui, key, armed),
            Screen::ShowBackup(words) => backup::show(ui, words, armed),
            Screen::CheckBackup(key) => {
                let title = format!("Check your backup of “{}”", inert(key));
                self.picker.show(ui, number, &title, "Check backup", armed)
            }
            Screen::EnterBackup => {
                let title = "Restore a share from its backup";
                self.picker.show(ui, number, title, "Restore share", armed)
            }
            Screen::ConfirmErase => erase(ui, &mut self.erase_typed, number, name, armed),
            screen => tell(ui, screen, armed),
        }
    }
}

impl Drop for PromptView {
    /// Locking drops the view with whatever was typed on its prompt.
    fn drop(&mut self) {
        self.picker.entry.clear();
        self.erase_typed.zeroize();
    }
}

fn keygen(ui: &mut Ui, check: &KeygenSummary, armed: bool) -> Option<Reply> {
    let body = |ui: &mut Ui| {
        boxed(ui, "Wallet", &check.key_name);
        ui.label(format!(
            "{} of {} signers must sign to spend.",
            check.threshold, check.signers
        ));
        ui.add_space(GAP);
        ui.label("Does this code match the one on the Frostsnap app and on every other signer?");
        let code = RichText::new(inert(&check.check_code))
            .monospace()
            .size(CHECK_CODE_SIZE);
        ui.label(code.strong());
    };
    layout(ui, "Check the new wallet", body, |ui, ()| {
        choice(ui, armed, "It matches")
    })
}

fn sign(ui: &mut Ui, task: &SignSummary, armed: bool) -> Option<Reply> {
    let title = match task {
        SignSummary::Bitcoin { .. } => "Sign this transaction?",
        SignSummary::Nostr { .. } => "Sign this Nostr event?",
        SignSummary::Test { .. } => "Sign this test message?",
    };
    let body = |ui: &mut Ui| match task {
        SignSummary::Bitcoin {
            network,
            outputs,
            fee,
            fee_rate_sats_per_vbyte,
        } => transaction(ui, network, outputs, fee.to_sat(), *fee_rate_sats_per_vbyte),
        SignSummary::Nostr { event_id, content } => {
            boxed(ui, "Event id", event_id);
            boxed(
                ui,
                "What the app says it reads (the signer can't check this text)",
                content,
            );
        }
        SignSummary::Test { message } => boxed(ui, "Message", message),
    };
    layout(ui, title, body, |ui, ()| choice(ui, armed, "Sign"))
}

fn transaction(ui: &mut Ui, network: &str, outputs: &[OutputSummary], fee: u64, rate: Option<f64>) {
    if network != MAINNET {
        warning(
            ui,
            &format!(
                "This is a {} transaction, not real bitcoin.",
                inert(network)
            ),
        );
        ui.add_space(GAP);
    }
    for (index, output) in outputs.iter().enumerate() {
        boxed(
            ui,
            &output_label(index + 1, output),
            &destination(&output.destination),
        );
    }
    let rate = rate.map_or(String::new(), |rate| format!(", at {rate:.1} sat/vB"));
    ui.label(RichText::new(format!("The fee is {}{rate}.", amount(fee))).strong());
}

fn output_label(number: usize, output: &OutputSummary) -> String {
    let amount = amount(output.amount.to_sat());
    match output.ours {
        None => format!("Output {number} sends {amount} to this address."),
        Some(Ours::Change) => {
            format!("Output {number} sends {amount} back to this wallet, as change.")
        }
        Some(Ours::Receive) => format!("Output {number} sends {amount} to this wallet."),
    }
}

fn verify_address(ui: &mut Ui, address: &AddressSummary, armed: bool) -> Option<Reply> {
    let body = |ui: &mut Ui| {
        ui.label(
            "Check it matches the address the Frostsnap app shows. If they differ, don't use this address.",
        );
        ui.add_space(GAP);
        let label = format!("Receive address #{}", address.index);
        boxed(ui, &label, &grouped(&inert(&address.address)));
    };
    layout(ui, "Check this address", body, |ui, ()| {
        only(ui, armed, "Done", Reply::Answer(Answer::Confirm))
    })
}

fn reveal_backup(ui: &mut Ui, key_name: &str, armed: bool) -> Option<Reply> {
    let body = |ui: &mut Ui| {
        boxed(ui, "Wallet", key_name);
        warning(ui, "Anyone who sees the backup words can take this share.");
        ui.label("Make sure nobody else can see this screen.");
    };
    layout(ui, "Show the backup?", body, |ui, ()| {
        choice(ui, armed, "Show the words")
    })
}

fn erase_field(number: u64) -> Id {
    Id::unique(("erase confirmation", number))
}

fn erase(
    ui: &mut Ui,
    typed: &mut String,
    number: u64,
    name: Option<&str>,
    armed: bool,
) -> Option<Reply> {
    let expected = inert(name.unwrap_or(ERASE_WORD));
    let body = |ui: &mut Ui| {
        warning(
            ui,
            "Its shares are gone for good unless you have their backups.",
        );
        ui.add_space(GAP);
        let label = ui.label(format!("Type “{expected}” to erase this signer."));
        let field = TextEdit::singleline(typed).id(erase_field(number));
        ui.add(field).labelled_by(label.id);
        typed.trim() == expected
    };
    layout(ui, "Erase this signer?", body, |ui, ready| {
        choice_if(ui, armed, ready, "Erase")
    })
}

/// `tell` draws a screen that only tells the user something, closed with OK.
fn tell(ui: &mut Ui, screen: &Screen, armed: bool) -> Option<Reply> {
    let (title, text) = match screen {
        Screen::NamePreview(name) => ("Name", format!("The app is naming it “{}”.", inert(name))),
        Screen::BackupChecked(true) => ("Backup check", "The backup matches this share.".into()),
        Screen::BackupChecked(false) => (
            "Backup check",
            "That backup doesn't match this share.".into(),
        ),
        Screen::BackupSaved(restored) => ("Restore", restored_text(restored)),
        _ => ("Update the Frostsnap app", APP_TOO_OLD.into()),
    };
    let body = |ui: &mut Ui| _ = ui.add(egui::Label::new(text).wrap());
    layout(ui, title, body, |ui, ()| {
        only(ui, armed, "OK", Reply::Close)
    })
}

fn restored_text(restored: &RestoredSummary) -> String {
    let key = restored
        .key_name
        .as_deref()
        .map_or("a wallet".into(), |key| format!("“{}”", inert(key)));
    let threshold = restored.threshold.map_or(String::new(), |t| {
        format!(" Any {t} of its shares can sign.")
    });
    format!(
        "This signer now holds share #{} of {key}.{threshold}",
        restored.share_index
    )
}
