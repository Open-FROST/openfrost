//! This module holds what the signer shows. The session's thread puts screens up through
//! [`SignerUi`], and the window draws them and hands back the user's answers.
//!
//! Every screen gets a new number. An answer names the screen it was given on and counts only
//! while that screen is up, so a click meant for one prompt can never answer a later prompt.

use signer_core::ui::{
    AddressSummary, Answer, BackupWords, KeygenSummary, RestoredSummary, SignSummary, SignerUi,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A `Screen` is one screen of the signer.
#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    /// This is the idle screen, with the signer, its cable and its status.
    Home,
    /// The app is naming the signer, with this name so far.
    NamePreview(String),
    /// The user compares the keygen check code.
    KeygenCheck(KeygenSummary),
    /// The user confirms what they are signing.
    Sign(SignSummary),
    /// The user compares an address with the app.
    VerifyAddress(AddressSummary),
    /// The signer asks whether to show the backup of the key with this name.
    RevealBackup(String),
    /// The signer shows a backup, and the user writes down its words.
    ShowBackup(BackupWords),
    /// The user enters the backup of the key with this name, to check the backup.
    CheckBackup(String),
    /// The signer says whether the backup the user entered matched.
    BackupChecked(bool),
    /// The user enters a backup, to restore its share.
    EnterBackup,
    /// The signer says which share it restored.
    BackupSaved(RestoredSummary),
    /// The user confirms erasing the signer.
    ConfirmErase,
    /// The signer tells the user to update the Frostsnap app.
    AppTooOld,
}

impl Screen {
    /// `takes` says whether this screen takes `answer`.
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

    /// `only_tells` says whether this screen only tells the user something, so the user may close
    /// the screen.
    pub fn only_tells(&self) -> bool {
        use Screen::*;
        matches!(
            self,
            NamePreview(_) | BackupChecked(_) | BackupSaved(_) | AppTooOld
        )
    }
}

/// `Shown` is the screen that is up, and its number.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// This is the screen's number. Every new screen gets a new number.
    pub number: u64,
    /// This is what the screen shows.
    pub screen: Screen,
    /// This is true once the user has answered the screen, until the session puts up the next
    /// screen.
    pub answered: bool,
}

struct State {
    shown: Shown,
    /// This is the user's answer, held for the session to take.
    answer: Option<Answer>,
}

impl State {
    /// `put_up` puts `screen` up under a new number, and drops any answer to the previous screen.
    /// It returns whether the screen changed, which is false for home over home.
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

/// A clone shares the same screen.
#[derive(Clone)]
pub struct Prompts {
    state: Arc<Mutex<State>>,
    wake: Wake,
}

impl Prompts {
    /// `wake` is called whenever the screen changes, so the window draws the new screen.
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

    /// This is the screen that is up now.
    pub fn shown(&self) -> Shown {
        self.state().shown.clone()
    }

    /// `answer` answers screen `number`. It returns false, and changes nothing, unless that screen
    /// is still up, unanswered, and takes this answer.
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

    /// `close` closes screen `number`, back to home, if it only informs the user. The
    /// check and the close happen under one lock, because the session may put up a prompt
    /// meanwhile, and that one must stay.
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

    /// `state` locks the state, even if a thread panicked holding it, because every write leaves
    /// it whole.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `LaptopUi` is the [`SignerUi`] the session drives. Each prompt is a screen in [`Prompts`].
pub struct LaptopUi(Prompts);

impl LaptopUi {
    /// `new` puts the session's prompts up in `prompts`.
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
