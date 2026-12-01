//! What the signer shows its user, and what the user answers.
//!
//! The app can't see the signer's screen, so the signer must show its user what it is about to
//! do and act only once they confirm on the signer (section 6 of the protocol). Each prompt
//! method replaces whatever is on screen and returns at once; the user's answer comes back later
//! through [`SignerUi::poll`]. That keeps the signer reading the app while a prompt is up, so a
//! `Cancel` from the app can dismiss it.

/// A share's backup: its index and 25 words.
pub type BackupWords = frost_backup::ShareBackup;

/// The user's answer to the prompt on screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Confirm,
    Cancel,
    /// The words the user entered, for [`SignerUi::enter_backup`] and
    /// [`SignerUi::check_backup`].
    Words(BackupWords),
}

/// Everything a signer's screen and input must do.
///
/// Every string in a summary except the check code and amounts comes from the app: show it inert,
/// so it can't move the cursor, hide text or forge lines of the screen.
pub trait SignerUi {
    /// Shows the name the user is typing for this signer in the app. No answer.
    fn name_preview(&mut self, name: &str);
    /// Asks the user to check the keygen code matches the app and every other signer.
    fn keygen_check(&mut self, check: &KeygenSummary);
    /// Asks the user to confirm what they are signing.
    fn sign(&mut self, task: &SignSummary);
    /// Shows an address for the user to compare with the app. Any answer closes it.
    fn verify_address(&mut self, address: &AddressSummary);
    /// Asks whether to show the backup words of a key. Nothing is shown before `Confirm`.
    fn reveal_backup(&mut self, key_name: &str);
    /// Shows the backup words. `Confirm` means the user has written them down.
    fn show_backup(&mut self, backup: &BackupWords);
    /// Asks the user to enter the backup of a key, to check it.
    fn check_backup(&mut self, key_name: &str);
    /// Tells the user whether the backup they entered matched. No answer.
    fn backup_checked(&mut self, matches: bool);
    /// Asks the user to enter a backup, to restore a share from it.
    fn enter_backup(&mut self);
    /// Tells the user a share was restored from the backup they entered. No answer.
    fn backup_saved(&mut self, restored: &RestoredSummary);
    /// Asks the user to confirm erasing everything on the signer.
    fn confirm_erase(&mut self);
    /// Takes down whatever is on screen and goes back to the signer's idle screen.
    fn dismiss(&mut self);
    /// "This Frostsnap app doesn't support other signers yet. Update the app."
    fn app_too_old(&mut self);
    /// The user's answer to the prompt on screen, once they have given one.
    fn poll(&mut self) -> Option<Answer>;
}

/// A borrowed screen is a screen too: a front-end keeps its screen when a session ends, to show
/// what happened.
impl<U: SignerUi + ?Sized> SignerUi for &mut U {
    fn name_preview(&mut self, name: &str) {
        (**self).name_preview(name)
    }
    fn keygen_check(&mut self, check: &KeygenSummary) {
        (**self).keygen_check(check)
    }
    fn sign(&mut self, task: &SignSummary) {
        (**self).sign(task)
    }
    fn verify_address(&mut self, address: &AddressSummary) {
        (**self).verify_address(address)
    }
    fn reveal_backup(&mut self, key_name: &str) {
        (**self).reveal_backup(key_name)
    }
    fn show_backup(&mut self, backup: &BackupWords) {
        (**self).show_backup(backup)
    }
    fn check_backup(&mut self, key_name: &str) {
        (**self).check_backup(key_name)
    }
    fn backup_checked(&mut self, matches: bool) {
        (**self).backup_checked(matches)
    }
    fn enter_backup(&mut self) {
        (**self).enter_backup()
    }
    fn backup_saved(&mut self, restored: &RestoredSummary) {
        (**self).backup_saved(restored)
    }
    fn confirm_erase(&mut self) {
        (**self).confirm_erase()
    }
    fn dismiss(&mut self) {
        (**self).dismiss()
    }
    fn app_too_old(&mut self) {
        (**self).app_too_old()
    }
    fn poll(&mut self) -> Option<Answer> {
        (**self).poll()
    }
}

/// The message shown when the app never acknowledges the signer.
pub const APP_TOO_OLD: &str =
    "This Frostsnap app doesn't support other signers yet. Update the app.";

/// What the user compares during keygen.
#[derive(Clone, Debug, PartialEq)]
pub struct KeygenSummary {
    pub key_name: String,
    pub threshold: u16,
    pub signers: u16,
    /// The keygen check code, which must match on the app and on every signer.
    pub check_code: String,
}

/// What a signature would sign.
#[derive(Clone, Debug, PartialEq)]
pub enum SignSummary {
    Bitcoin {
        network: String,
        outputs: Vec<OutputSummary>,
        fee: bitcoin::Amount,
        fee_rate_sats_per_vbyte: Option<f64>,
    },
    /// The signer signs the event's hash, and shows a request only when its id is that hash.
    /// The content is what the app says the event holds: it can't be checked here.
    Nostr {
        event_id: String,
        content: String,
    },
    Test {
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutputSummary {
    /// An address, or the script in hex when it has no address form.
    pub destination: String,
    pub amount: bitcoin::Amount,
    /// `Some` when the output pays this wallet.
    pub ours: Option<Ours>,
}

/// How an output pays back to this wallet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ours {
    Change,
    Receive,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddressSummary {
    pub address: String,
    /// The address's index in the wallet's receive addresses.
    pub index: u32,
}

/// What a restore saved.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredSummary {
    pub key_name: Option<String>,
    pub share_index: String,
    pub threshold: Option<u16>,
}
