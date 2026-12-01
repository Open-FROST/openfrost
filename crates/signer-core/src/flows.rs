//! What the signer does with each message from the app, mirroring Frostsnap firmware's main loop
//! (`device/src/esp32_run.rs`): which `frostsnap_core` call it makes, what it shows the user,
//! and what it sends back.

use crate::signer::Signer;
use crate::ui::{Answer, SignerUi};
use frostsnap_comms::{CommsMisc, CoordinatorSendBody, DeviceName, DeviceSendBody, NameCommand};
use frostsnap_core::device::DeviceToUserMessage;
use frostsnap_core::message::{signing::DeviceSigning, DeviceSend, DeviceToCoordinatorMessage};
use frostsnap_core::DeviceId;
use rand::rngs::OsRng;
use std::io;

/// What the session must do for the flows.
#[derive(Debug)]
// Actions live only until the session acts on them, so boxing the common variant buys nothing.
#[allow(clippy::large_enum_variant)]
pub enum Action {
    Send(DeviceSendBody),
    /// The user confirmed erasing the signer: call [`Flows::erase`].
    Erase,
}

pub struct Flows<U> {
    signer: Signer,
    ui: U,
    /// The name the app last previewed, saved when keygen or a restore finishes.
    pending_name: Option<DeviceName>,
}

impl<U: SignerUi> Flows<U> {
    pub fn new(signer: Signer, ui: U) -> Self {
        Flows {
            signer,
            ui,
            pending_name: None,
        }
    }

    pub fn device_id(&self) -> DeviceId {
        self.signer.device_id()
    }

    pub fn ui(&mut self) -> &mut U {
        &mut self.ui
    }

    /// What the signer says once the app acks it: its name, or that it needs one.
    pub fn greeting(&self) -> DeviceSendBody {
        match self.signer.name() {
            Some(name) => DeviceSendBody::SetName { name: name.clone() },
            None => DeviceSendBody::NeedName,
        }
    }

    /// Drops whatever is in progress or on screen, the pending name included.
    pub fn reset(&mut self) {
        self.signer.core().clear_tmp_data();
        self.pending_name = None;
        self.ui.dismiss();
    }

    /// Erases the signer. Returns the confirmation for the app, which exists only once the state
    /// directory is gone.
    pub fn erase(self) -> io::Result<DeviceSendBody> {
        self.signer.erase()?;
        Ok(DeviceSendBody::Misc(CommsMisc::EraseConfirmed))
    }

    /// Handles one message from the app.
    pub fn handle(&mut self, body: CoordinatorSendBody) -> io::Result<Vec<Action>> {
        match body {
            CoordinatorSendBody::Cancel => self.reset(),
            CoordinatorSendBody::Naming(NameCommand::Preview(name)) => {
                self.ui.name_preview(&name);
                self.pending_name = Some(name);
            }
            CoordinatorSendBody::Core(message) => return self.core_message(message),
            // The ack is the session's business. The rest are for Frostsnap firmware only, or
            // retired, and a v1 signer ignores them.
            CoordinatorSendBody::AnnounceAck
            | CoordinatorSendBody::Naming(NameCommand::_Prompt(_))
            | CoordinatorSendBody::Upgrade(_)
            | CoordinatorSendBody::GenuineCheck(_)
            | CoordinatorSendBody::_LegacyChallenge(_)
            | CoordinatorSendBody::DataErase => {}
        }
        Ok(vec![])
    }

    /// Acts on the user's answer to the prompt on screen, if they have given one.
    pub fn poll_ui(&mut self) -> io::Result<Vec<Action>> {
        match self.ui.poll() {
            Some(answer) => self.answer(answer),
            None => Ok(vec![]),
        }
    }

    fn answer(&mut self, _answer: Answer) -> io::Result<Vec<Action>> {
        Ok(vec![])
    }

    fn core_message(
        &mut self,
        message: frostsnap_core::message::CoordinatorToDeviceMessage,
    ) -> io::Result<Vec<Action>> {
        let sends = match self
            .signer
            .core()
            .recv_coordinator_message(message, &mut OsRng)
        {
            Ok(sends) => sends,
            Err(e) => return Ok(vec![debug(e)]),
        };
        self.signer.save()?;
        self.device_sends(sends)
    }

    fn device_sends(
        &mut self,
        sends: impl IntoIterator<Item = DeviceSend>,
    ) -> io::Result<Vec<Action>> {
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
            DeviceToUserMessage::NonceJobs(mut batch) => {
                batch.run_until_finished(&mut self.signer.prf());
                let segments = batch.into_segments();
                Ok(vec![core(DeviceToCoordinatorMessage::Signing(
                    DeviceSigning::NonceResponse { segments },
                ))])
            }
            _ => Ok(vec![]),
        }
    }
}

fn core(message: DeviceToCoordinatorMessage) -> Action {
    Action::Send(DeviceSendBody::Core(message))
}

/// A note for the app's log about a message the signer couldn't act on.
fn debug(error: impl core::fmt::Display) -> Action {
    Action::Send(DeviceSendBody::Debug {
        message: format!("couldn't handle that: {error}"),
    })
}
