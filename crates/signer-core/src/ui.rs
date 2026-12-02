//! This module defines what the signer shows its user, and what the user answers.
//!
//! The app can't see the signer's screen, so the signer must show its user what it is about to
//! do and act only once they confirm on the signer (section 6 of the protocol). Each prompt
//! method replaces whatever is on screen and returns at once. The user's answer comes back later
//! through [`SignerUi::poll`]. That keeps the signer reading the app while a prompt is up, so a
//! `Cancel` from the app can dismiss the prompt.

/// This is a share's backup, with its index and 25 words.
pub type BackupWords = frost_backup::ShareBackup;

/// An `Answer` is the user's answer to the prompt on screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The user confirmed the prompt.
    Confirm,
    /// The user refused or left the prompt.
    Cancel,
    /// The user entered these words, for [`SignerUi::enter_backup`] and
    /// [`SignerUi::check_backup`].
    Words(BackupWords),
}

/// `SignerUi` is the screen and input every signer provides, with one method for each thing the
/// user must see or confirm.
///
/// Every string in a summary except the check code and amounts comes from the app. A signer shows
/// it inert, so it can't move the cursor, hide text or forge lines of the screen.
pub trait SignerUi {
    /// `name_preview` shows the name the user is typing for this signer in the app. It takes no
    /// answer.
    fn name_preview(&mut self, name: &str);
    /// `keygen_check` asks the user to check that the keygen code matches the app and every other
    /// signer.
    fn keygen_check(&mut self, check: &KeygenSummary);
    /// `sign` asks the user to confirm what they are signing.
    fn sign(&mut self, task: &SignSummary);
    /// `verify_address` shows an address for the user to compare with the app. Any answer closes
    /// the prompt.
    fn verify_address(&mut self, address: &AddressSummary);
    /// `reveal_backup` asks whether to show the backup words of a key. Nothing is shown before
    /// `Confirm`.
    fn reveal_backup(&mut self, key_name: &str);
    /// `show_backup` shows the backup words. `Confirm` means the user has written down the words.
    fn show_backup(&mut self, backup: &BackupWords);
    /// `check_backup` asks the user to enter the backup of a key, to check the backup.
    fn check_backup(&mut self, key_name: &str);
    /// `backup_checked` tells the user whether the backup they entered matched. It takes no
    /// answer.
    fn backup_checked(&mut self, matches: bool);
    /// `enter_backup` asks the user to enter a backup, to restore its share.
    fn enter_backup(&mut self);
    /// `backup_saved` tells the user a share was restored from the backup they entered. It takes
    /// no answer.
    fn backup_saved(&mut self, restored: &RestoredSummary);
    /// `confirm_erase` asks the user to confirm erasing everything on the signer.
    fn confirm_erase(&mut self);
    /// `dismiss` takes down whatever is on screen and goes back to the signer's idle screen.
    fn dismiss(&mut self);
    /// `app_too_old` tells the user "This Frostsnap app doesn't support other signers yet. Update
    /// the app."
    fn app_too_old(&mut self);
    /// `poll` returns the user's answer to the prompt on screen, once the user has answered.
    fn poll(&mut self) -> Option<Answer>;
}

/// A borrowed screen is a screen too. A front-end keeps its screen when a session ends, to show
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

/// This is the message a signer shows when the app never acknowledges the signer's announcement.
pub const APP_TOO_OLD: &str =
    "This Frostsnap app doesn't support other signers yet. Update the app.";

/// A `KeygenSummary` holds what the user compares during keygen.
#[derive(Clone, Debug, PartialEq)]
pub struct KeygenSummary {
    /// This is the new key's name, unchanged from the app.
    pub key_name: String,
    /// This is how many signers must sign.
    pub threshold: u16,
    /// This is how many signers hold a share of the key.
    pub signers: u16,
    /// This is the keygen check code, which must match on the app and on every signer.
    pub check_code: String,
}

/// A `SignSummary` says what a signing request asks the signer to sign.
#[derive(Clone, Debug, PartialEq)]
pub enum SignSummary {
    /// The task is a Bitcoin transaction.
    Bitcoin {
        /// This is the network the transaction is for, such as `bitcoin` or `signet`.
        network: String,
        /// These are the transaction's outputs, in order.
        outputs: Vec<OutputSummary>,
        /// This is the fee the transaction pays.
        fee: bitcoin::Amount,
        /// This is the fee rate in sat/vB, when `frostsnap_core` can compute the rate.
        fee_rate_sats_per_vbyte: Option<f64>,
    },
    /// The task is a Nostr event. The signer signs the event's hash, and shows a request only when
    /// its id is that hash. The content is what the app says the event holds, and the signer can't
    /// check that claim.
    Nostr {
        /// This is the event's id, which is the hash the signer signs.
        event_id: String,
        /// This is the event's content, unchanged from the app.
        content: String,
    },
    /// The task is a test message.
    Test {
        /// This is the message, unchanged from the app.
        message: String,
    },
}

/// An `OutputSummary` is one output of a transaction, in the form the signer shows on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputSummary {
    /// This is an address, or the script in hex when the output has no address form.
    pub destination: String,
    /// This is the amount the output pays.
    pub amount: bitcoin::Amount,
    /// This is `Some` when the output pays this wallet.
    pub ours: Option<Ours>,
}

/// `Ours` says how an output pays back to this wallet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ours {
    /// The output pays a change address of this wallet.
    Change,
    /// The output pays a receive address of this wallet.
    Receive,
}

/// An `AddressSummary` is an address for the user to compare with the app.
#[derive(Clone, Debug, PartialEq)]
pub struct AddressSummary {
    /// This is the address, as text.
    pub address: String,
    /// This is the address's index among the wallet's receive addresses.
    pub index: u32,
}

/// A `RestoredSummary` says what a restore saved.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredSummary {
    /// This is the name of the key the share belongs to, when the app gave a name.
    pub key_name: Option<String>,
    /// This is the share's index, as a number when it is small and in full otherwise.
    pub share_index: String,
    /// This is how many signers must sign, when the app gave the threshold.
    pub threshold: Option<u16>,
}
