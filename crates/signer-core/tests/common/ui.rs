//! A user who answers prompts from a script, and a record of everything they were shown.

use signer_core::ui::{
    AddressSummary, Answer, BackupWords, KeygenSummary, RestoredSummary, SignSummary, SignerUi,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    NamePreview(String),
    KeygenCheck(KeygenSummary),
    Sign(SignSummary),
    VerifyAddress(AddressSummary),
    RevealBackup(String),
    ShowBackup(BackupWords),
    CheckBackup(String),
    BackupChecked(bool),
    EnterBackup,
    BackupSaved(RestoredSummary),
    ConfirmErase,
    Dismiss,
    AppTooOld,
}

#[derive(Default)]
struct Script {
    shown: Vec<Shown>,
    /// Answers given in turn, one per prompt that waits for an answer.
    answers: VecDeque<Answer>,
    /// The answer once `answers` is empty. `None` leaves prompts unanswered.
    otherwise: Option<Answer>,
    /// A prompt is on screen and hasn't been answered.
    waiting: bool,
}

/// Cloning shares the script, so a test keeps a handle on a UI it has passed to `Flows`.
#[derive(Clone, Default)]
pub struct ScriptedUi(Arc<Mutex<Script>>);

impl ScriptedUi {
    pub fn answering(answer: Answer) -> Self {
        let ui = Self::default();
        ui.0.lock().unwrap().otherwise = Some(answer);
        ui
    }

    pub fn then(&self, answer: Answer) -> &Self {
        self.0.lock().unwrap().answers.push_back(answer);
        self
    }

    pub fn otherwise(&self, answer: Option<Answer>) {
        self.0.lock().unwrap().otherwise = answer;
    }

    /// Answers whatever is on screen, or was: a user pressing a button as the prompt goes.
    pub fn press(&self, answer: Answer) {
        let mut script = self.0.lock().unwrap();
        script.answers.push_front(answer);
        script.waiting = true;
    }

    /// Whether the user has an answer for the prompt on screen.
    pub fn will_answer(&self) -> bool {
        let script = self.0.lock().unwrap();
        script.waiting && (!script.answers.is_empty() || script.otherwise.is_some())
    }

    pub fn shown(&self) -> Vec<Shown> {
        self.0.lock().unwrap().shown.clone()
    }

    pub fn clear(&self) {
        self.0.lock().unwrap().shown.clear();
    }

    fn show(&mut self, shown: Shown, waits: bool) {
        let mut script = self.0.lock().unwrap();
        script.shown.push(shown);
        script.waiting = waits;
    }
}

impl SignerUi for ScriptedUi {
    fn name_preview(&mut self, name: &str) {
        self.show(Shown::NamePreview(name.into()), false);
    }
    fn keygen_check(&mut self, check: &KeygenSummary) {
        self.show(Shown::KeygenCheck(check.clone()), true);
    }
    fn sign(&mut self, task: &SignSummary) {
        self.show(Shown::Sign(task.clone()), true);
    }
    fn verify_address(&mut self, address: &AddressSummary) {
        self.show(Shown::VerifyAddress(address.clone()), true);
    }
    fn reveal_backup(&mut self, key_name: &str) {
        self.show(Shown::RevealBackup(key_name.into()), true);
    }
    fn show_backup(&mut self, backup: &BackupWords) {
        self.show(Shown::ShowBackup(backup.clone()), true);
    }
    fn check_backup(&mut self, key_name: &str) {
        self.show(Shown::CheckBackup(key_name.into()), true);
    }
    fn backup_checked(&mut self, matches: bool) {
        self.show(Shown::BackupChecked(matches), false);
    }
    fn enter_backup(&mut self) {
        self.show(Shown::EnterBackup, true);
    }
    fn backup_saved(&mut self, restored: &RestoredSummary) {
        self.show(Shown::BackupSaved(restored.clone()), false);
    }
    fn confirm_erase(&mut self) {
        self.show(Shown::ConfirmErase, true);
    }
    fn dismiss(&mut self) {
        self.show(Shown::Dismiss, false);
    }
    fn app_too_old(&mut self) {
        self.show(Shown::AppTooOld, false);
    }
    fn poll(&mut self) -> Option<Answer> {
        let mut script = self.0.lock().unwrap();
        if !script.waiting {
            return None;
        }
        let answer = script
            .answers
            .pop_front()
            .or_else(|| script.otherwise.clone())?;
        script.waiting = false;
        Some(answer)
    }
}
