//! The flows decide what the signer does with each message from the app, mirroring Frostsnap
//! firmware's main loop (`device/src/esp32_run.rs`). They choose which `frostsnap_core` call to
//! make, what to show the user, and what to send the app.
//!
//! Nothing is signed, acked, revealed, recorded or erased for the app without the user's answer on
//! the signer. Each prompt keeps the `frostsnap_core` phase it needs, and only a matching answer
//! advances that phase. Name previews show at once, and nonces and consolidation need no answer, as
//! on Frostsnap devices.

mod backup;

use crate::signer::Signer;
use crate::summary;
use crate::ui::{Answer, SignerUi};
use frostsnap_comms::{CommsMisc, CoordinatorSendBody, DeviceName, DeviceSendBody, NameCommand};
use frostsnap_core::device::restoration::{BackupDisplayPhase, EnterBackupPhase};
use frostsnap_core::device::{DeviceToUserMessage, KeyGenPhase3, SignPhase1};
use frostsnap_core::device_nonces::NonceJobBatch;
use frostsnap_core::message::{
    signing::DeviceSigning, CoordinatorToDeviceMessage, DeviceSend, DeviceToCoordinatorMessage,
};
use frostsnap_core::DeviceId;
use rand::rngs::OsRng;
use std::io;

/// An `Action` is a step the flows ask the session to take.
#[derive(Debug)]
// Actions live only until the session acts on them, so boxing the common variant brings no gain.
#[allow(clippy::large_enum_variant)]
pub enum Action {
    /// The session sends this body to the app, once the app has acked the signer.
    Send(DeviceSendBody),
    /// The user confirmed erasing the signer, and the session then calls [`Flows::erase`].
    Erase,
}

/// A `Prompt` is the prompt on screen, and it holds the phase that its answer changes.
enum Prompt {
    KeygenCheck(Box<KeyGenPhase3>),
    Sign(Box<SignPhase1>),
    VerifyAddress,
    RevealBackup(Box<BackupDisplayPhase>),
    BackupShown,
    CheckBackup(Box<BackupDisplayPhase>),
    EnterBackup(EnterBackupPhase),
    Erase,
}

/// `Flows` holds the signer, its screen and the prompt on screen. It turns each message from the
/// app into `frostsnap_core` calls, prompts and replies.
pub struct Flows<U> {
    signer: Signer,
    ui: U,
    prompt: Option<Prompt>,
    /// This is the name the app last previewed, saved when keygen or a restore finishes.
    pending_name: Option<DeviceName>,
    /// These are the nonces being made, a slice per poll, the way Frostsnap firmware makes them
    /// between messages.
    nonce_jobs: Option<NonceJobBatch>,
}

/// This is how many nonces one poll makes. It is about a millisecond's work, so the signer keeps
/// hearing the app.
const NONCES_PER_POLL: usize = 8;

impl<U: SignerUi> Flows<U> {
    /// `new` sets up the flows for `signer`, with prompts shown on `ui`.
    pub fn new(signer: Signer, ui: U) -> Self {
        Flows {
            signer,
            ui,
            prompt: None,
            pending_name: None,
            nonce_jobs: None,
        }
    }

    /// This is the signer's device id.
    pub fn device_id(&self) -> DeviceId {
        self.signer.device_id()
    }

    /// This is the signer's screen and input.
    pub fn ui(&mut self) -> &mut U {
        &mut self.ui
    }

    /// `busy` says whether the signer still has nonces to make in the background.
    pub fn busy(&self) -> bool {
        self.nonce_jobs.is_some()
    }

    /// `greeting` is what the signer sends once the app acks it, which is its name or a request
    /// for a name.
    pub fn greeting(&self) -> DeviceSendBody {
        match self.signer.name() {
            Some(name) => DeviceSendBody::SetName { name: name.clone() },
            None => DeviceSendBody::NeedName,
        }
    }

    /// `reset` drops whatever is in progress or on screen, the pending name included.
    pub fn reset(&mut self) {
        self.signer.core().clear_tmp_data();
        self.prompt = None;
        self.pending_name = None;
        self.nonce_jobs = None;
        self.ui.dismiss();
    }

    /// `erase` erases the signer and returns the confirmation for the app, which exists only once
    /// the state directory is gone.
    pub fn erase(self) -> io::Result<DeviceSendBody> {
        self.signer.erase()?;
        Ok(DeviceSendBody::Misc(CommsMisc::EraseConfirmed))
    }

    /// `handle` acts on one message from the app.
    pub fn handle(&mut self, body: CoordinatorSendBody) -> io::Result<Vec<Action>> {
        match body {
            CoordinatorSendBody::Cancel => self.reset(),
            CoordinatorSendBody::Naming(NameCommand::Preview(name)) => {
                // The naming screen replaces whatever prompt was up, as on Frostsnap devices.
                self.prompt = None;
                self.ui.name_preview(&name);
                self.pending_name = Some(name);
            }
            CoordinatorSendBody::Core(message) => return self.core_message(message),
            CoordinatorSendBody::DataErase => self.show(Prompt::Erase),
            // The ack is the session's business. The rest are for Frostsnap firmware only, or
            // retired, and a v1 signer ignores those messages.
            CoordinatorSendBody::AnnounceAck
            | CoordinatorSendBody::Naming(NameCommand::_Prompt(_))
            | CoordinatorSendBody::Upgrade(_)
            | CoordinatorSendBody::GenuineCheck(_)
            | CoordinatorSendBody::_LegacyChallenge(_) => {}
        }
        Ok(vec![])
    }

    /// `poll` makes a slice of any nonces due, and acts on the user's answer to the prompt on
    /// screen, if the user has answered.
    pub fn poll(&mut self) -> io::Result<Vec<Action>> {
        let mut actions = self.make_nonces();
        actions.extend(self.answer()?);
        Ok(actions)
    }

    fn make_nonces(&mut self) -> Vec<Action> {
        let Some(batch) = self.nonce_jobs.as_mut() else {
            return vec![];
        };
        let mut prf = self.signer.prf();
        let finished = (0..NONCES_PER_POLL).any(|_| batch.do_work(&mut prf));
        if !finished {
            return vec![];
        }
        let segments = self
            .nonce_jobs
            .take()
            .expect("the nonce jobs have finished")
            .into_segments();
        let response = DeviceSigning::NonceResponse { segments };
        vec![core(DeviceToCoordinatorMessage::Signing(response))]
    }

    fn answer(&mut self) -> io::Result<Vec<Action>> {
        let Some(answer) = self.ui.poll() else {
            return Ok(vec![]);
        };
        let Some(prompt) = self.prompt.take() else {
            return Ok(vec![]);
        };
        match (prompt, answer) {
            (_, Answer::Cancel) | (Prompt::VerifyAddress, _) => self.done(vec![]),
            (Prompt::KeygenCheck(phase), Answer::Confirm) => self.keygen_ack(*phase),
            (Prompt::Sign(phase), Answer::Confirm) => self.sign_ack(*phase),
            (Prompt::RevealBackup(phase), Answer::Confirm) => self.reveal_backup(&phase),
            (Prompt::BackupShown, Answer::Confirm) => {
                self.done(vec![misc(CommsMisc::BackupRecorded)])
            }
            (Prompt::CheckBackup(phase), Answer::Words(words)) => self.check_backup(&phase, words),
            (Prompt::EnterBackup(phase), Answer::Words(words)) => self.enter_backup(phase, words),
            (Prompt::Erase, Answer::Confirm) => Ok(vec![Action::Erase]),
            // An answer that doesn't fit the prompt leaves it on screen.
            (prompt, _) => {
                self.prompt = Some(prompt);
                Ok(vec![])
            }
        }
    }

    fn show(&mut self, prompt: Prompt) {
        match &prompt {
            Prompt::KeygenCheck(phase) => self.ui.keygen_check(&summary::keygen(phase)),
            Prompt::Sign(phase) => self.ui.sign(&summary::sign(phase.sign_task())),
            Prompt::RevealBackup(phase) => self.ui.reveal_backup(&phase.key_name),
            Prompt::CheckBackup(phase) => self.ui.check_backup(&phase.key_name),
            Prompt::EnterBackup(_) => self.ui.enter_backup(),
            Prompt::Erase => self.ui.confirm_erase(),
            // Shown by the caller, which has what they show.
            Prompt::VerifyAddress | Prompt::BackupShown => {}
        }
        self.prompt = Some(prompt);
    }

    /// `done` ends a flow and goes back to the idle screen. Whatever prompt was up goes with it,
    /// as on Frostsnap devices, so no answer can reach it later.
    fn done(&mut self, actions: Vec<Action>) -> io::Result<Vec<Action>> {
        self.prompt = None;
        self.ui.dismiss();
        Ok(actions)
    }

    fn core_message(&mut self, message: CoordinatorToDeviceMessage) -> io::Result<Vec<Action>> {
        match self
            .signer
            .core()
            .recv_coordinator_message(message, &mut OsRng)
        {
            Ok(sends) => self.device_sends(sends),
            Err(e) => Ok(vec![debug(e)]),
        }
    }

    /// `device_sends` saves what the core staged, then turns its output into sends and prompts.
    /// Saving first means nothing goes to the app that the signer could forget.
    fn device_sends(
        &mut self,
        sends: impl IntoIterator<Item = DeviceSend>,
    ) -> io::Result<Vec<Action>> {
        self.signer.save()?;
        let mut actions = vec![];
        for send in sends {
            match send {
                DeviceSend::ToCoordinator(message) => actions.push(core(*message)),
                DeviceSend::ToUser(message) => actions.extend(self.user_message(*message)?),
            }
        }
        Ok(actions)
    }

    fn user_message(&mut self, message: DeviceToUserMessage) -> io::Result<Vec<Action>> {
        match message {
            DeviceToUserMessage::CheckKeyGen { phase } => self.show(Prompt::KeygenCheck(phase)),
            DeviceToUserMessage::SignatureRequest { phase } => {
                if let Some(why) = summary::unshowable(phase.sign_task()) {
                    return Ok(vec![debug(why)]);
                }
                self.show(Prompt::Sign(phase))
            }
            DeviceToUserMessage::VerifyAddress {
                address,
                bip32_path,
            } => {
                self.ui
                    .verify_address(&summary::address(&address, bip32_path));
                self.show(Prompt::VerifyAddress);
            }
            DeviceToUserMessage::FinalizeKeyGen { .. } => return self.save_pending_name(),
            DeviceToUserMessage::Restoration(restoration) => return self.restoration(*restoration),
            DeviceToUserMessage::NonceJobs(batch) => self.nonce_jobs = Some(batch),
        }
        Ok(vec![])
    }

    /// `save_pending_name` saves the name the app previewed, if there is one, and tells the app.
    fn save_pending_name(&mut self) -> io::Result<Vec<Action>> {
        let Some(name) = self.pending_name.take() else {
            return self.done(vec![]);
        };
        self.signer.save_name(name.clone())?;
        self.done(vec![Action::Send(DeviceSendBody::SetName { name })])
    }

    fn keygen_ack(&mut self, phase: KeyGenPhase3) -> io::Result<Vec<Action>> {
        let (core, mut prf) = self.signer.core_and_prf();
        let actions = match core.keygen_ack(phase, &mut prf, &mut OsRng) {
            Ok(ack) => self.device_sends(ack)?,
            Err(e) => vec![debug(e)],
        };
        self.done(actions)
    }

    /// `sign_ack` writes the nonce slot to disk and reads it back before it returns the shares.
    fn sign_ack(&mut self, phase: SignPhase1) -> io::Result<Vec<Action>> {
        let (core, mut prf) = self.signer.core_and_prf();
        let actions = match core.sign_ack(phase, &mut prf) {
            Ok(sends) => self.device_sends(sends)?,
            Err(e) => vec![debug(e)],
        };
        self.done(actions)
    }
}

fn core(message: DeviceToCoordinatorMessage) -> Action {
    Action::Send(DeviceSendBody::Core(message))
}

fn misc(message: CommsMisc) -> Action {
    Action::Send(DeviceSendBody::Misc(message))
}

/// `debug` writes a note for the app's log about a message the signer couldn't handle.
fn debug(error: impl core::fmt::Display) -> Action {
    Action::Send(DeviceSendBody::Debug {
        message: format!("couldn't handle that: {error}"),
    })
}
