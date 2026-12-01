//! What the signer shows, shared by the session's thread, which puts screens up through
//! [`SignerUi`], and the window, which draws them and hands back the user's answers.
//!
//! Every screen gets a new number. An answer names the screen it was given on and counts only
//! while that screen is up, so a click meant for one prompt can never answer the next.

use signer_core::ui::{
    AddressSummary, Answer, BackupWords, KeygenSummary, RestoredSummary, SignSummary, SignerUi,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A screen of the signer.
#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    /// The idle screen: the signer, its cable, and its status.
    Home,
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
    AppTooOld,
}

impl Screen {
    /// Whether this screen takes `answer`.
    pub fn takes(&self, answer: &Answer) -> bool {
        use Screen::*;
        matches!(
            (self, answer),
            (
                CheckBackup(_) | EnterBackup,
                Answer::Words(_) | Answer::Cancel
            ) | (
                KeygenCheck(_)
                    | Sign(_)
                    | VerifyAddress(_)
                    | RevealBackup(_)
                    | ShowBackup(_)
                    | ConfirmErase,
                Answer::Confirm | Answer::Cancel,
            )
        )
    }

    /// Whether this screen only tells the user something, so they may close it.
    pub fn only_tells(&self) -> bool {
        use Screen::*;
        matches!(
            self,
            NamePreview(_) | BackupChecked(_) | BackupSaved(_) | AppTooOld
        )
    }
}

/// The screen that is up, and its number.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub number: u64,
    pub screen: Screen,
    /// The user has answered it, and the session hasn't put up the next screen yet.
    pub answered: bool,
}

struct State {
    shown: Shown,
    /// The user's answer, until the session takes it.
    answer: Option<Answer>,
}

impl State {
    /// Puts `screen` up under a new number, dropping any answer to the one before. Returns
    /// whether the screen changed: home over home doesn't.
    fn put_up(&mut self, screen: Screen) -> bool {
        if screen == Screen::Home && self.shown.screen == Screen::Home {
            return false;
        }
        self.shown = Shown {
            number: self.shown.number + 1,
            screen,
            answered: false,
        };
        self.answer = None;
        true
    }
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Cloning shares the screen.
#[derive(Clone)]
pub struct Prompts {
    state: Arc<Mutex<State>>,
    wake: Wake,
}

impl Prompts {
    /// `wake` is called whenever the screen changes, so the window draws it.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shown = Shown {
            number: 0,
            screen: Screen::Home,
            answered: false,
        };
        Prompts {
            state: Arc::new(Mutex::new(State {
                shown,
                answer: None,
            })),
            wake: Arc::new(wake),
        }
    }

    pub fn shown(&self) -> Shown {
        self.state().shown.clone()
    }

    /// Answers screen `number`. Returns false, and does nothing, unless that screen is still up,
    /// unanswered, and takes this answer.
    pub fn answer(&self, number: u64, answer: Answer) -> bool {
        let mut state = self.state();
        let shown = &mut state.shown;
        if shown.number != number || shown.answered || !shown.screen.takes(&answer) {
            return false;
        }
        shown.answered = true;
        state.answer = Some(answer);
        drop(state);
        (self.wake)();
        true
    }

    /// Closes screen `number`, back to home, if it only tells the user something.
    /// Checked and done under one lock: the session may put up a prompt meanwhile, and that one
    /// must stay.
    pub fn close(&self, number: u64) {
        let mut state = self.state();
        if state.shown.number == number && state.shown.screen.only_tells() {
            state.put_up(Screen::Home);
            drop(state);
            (self.wake)();
        }
    }

    fn put_up(&self, screen: Screen) {
        if self.state().put_up(screen) {
            (self.wake)();
        }
    }

    fn take_answer(&self) -> Option<Answer> {
        self.state().answer.take()
    }

    /// The state, even if a thread panicked holding it: every write leaves it whole.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The [`SignerUi`] the session drives: each prompt is a screen in [`Prompts`].
pub struct LaptopUi(Prompts);

impl LaptopUi {
    pub fn new(prompts: Prompts) -> Self {
        LaptopUi(prompts)
    }
}

impl SignerUi for LaptopUi {
    fn name_preview(&mut self, name: &str) {
        self.0.put_up(Screen::NamePreview(name.into()));
    }
    fn keygen_check(&mut self, check: &KeygenSummary) {
        self.0.put_up(Screen::KeygenCheck(check.clone()));
    }
    fn sign(&mut self, task: &SignSummary) {
        self.0.put_up(Screen::Sign(task.clone()));
    }
    fn verify_address(&mut self, address: &AddressSummary) {
        self.0.put_up(Screen::VerifyAddress(address.clone()));
    }
    fn reveal_backup(&mut self, key_name: &str) {
        self.0.put_up(Screen::RevealBackup(key_name.into()));
    }
    fn show_backup(&mut self, backup: &BackupWords) {
        self.0.put_up(Screen::ShowBackup(backup.clone()));
    }
    fn check_backup(&mut self, key_name: &str) {
        self.0.put_up(Screen::CheckBackup(key_name.into()));
    }
    fn backup_checked(&mut self, matches: bool) {
        self.0.put_up(Screen::BackupChecked(matches));
    }
    fn enter_backup(&mut self) {
        self.0.put_up(Screen::EnterBackup);
    }
    fn backup_saved(&mut self, restored: &RestoredSummary) {
        self.0.put_up(Screen::BackupSaved(restored.clone()));
    }
    fn confirm_erase(&mut self) {
        self.0.put_up(Screen::ConfirmErase);
    }
    fn dismiss(&mut self) {
        self.0.put_up(Screen::Home);
    }
    fn app_too_old(&mut self) {
        self.0.put_up(Screen::AppTooOld);
    }
    fn poll(&mut self) -> Option<Answer> {
        self.0.take_answer()
    }
}
