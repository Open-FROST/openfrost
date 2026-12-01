//! A Frostsnap app (`frostsnap_core`'s coordinator) with plain `FrostSigner`s standing in for
//! Frostsnap devices, and our signer running through its flows with a scripted user. Messages
//! pass at the core level, as in `frostsnap_core/tests/common`.

use super::ui::ScriptedUi;
use frostsnap_coordinator::frostsnap_comms::{CoordinatorSendBody, DeviceSendBody};
use frostsnap_coordinator::frostsnap_core::coordinator::restoration::{
    PhysicalBackupPhase, ToUserRestoration,
};
use frostsnap_coordinator::frostsnap_core::coordinator::{
    BeginKeygen, CoordinatorSend, CoordinatorToUserKeyGenMessage, CoordinatorToUserMessage,
    CoordinatorToUserSigningMessage, FrostCoordinator,
};
use frostsnap_coordinator::frostsnap_core::device::restoration::ToUserRestoration as DeviceRestoration;
use frostsnap_coordinator::frostsnap_core::device::{DeviceToUserMessage, FrostSigner, KeyPurpose};
use frostsnap_coordinator::frostsnap_core::message::{
    signing::{CoordinatorSigning, DeviceSigning},
    CoordinatorToDeviceMessage, DeviceSend, DeviceToCoordinatorMessage,
};
use frostsnap_coordinator::frostsnap_core::nonce_stream::NonceStreamId;
use frostsnap_coordinator::frostsnap_core::schnorr_fun::Signature;
use frostsnap_coordinator::frostsnap_core::{
    AccessStructureRef, DeviceId, SignSessionId, SymmetricKey, WireSignTask,
};
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha20Rng;
use signer_core::flows::{Action, Flows};
use signer_core::prf::DeviceSecret;
use signer_core::ui::BackupWords;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

/// The key the app encrypts its share of the wallet's secrets under.
pub const APP_KEY: SymmetricKey = SymmetricKey([42; 32]);
const STAND_IN_PRF: [u8; 32] = [7; 32];

enum Msg {
    ToDevice(DeviceId, CoordinatorToDeviceMessage),
    FromDevice(DeviceId, DeviceToCoordinatorMessage),
}

pub struct Net {
    pub app: FrostCoordinator,
    pub stand_ins: BTreeMap<DeviceId, FrostSigner>,
    /// Our signer; `None` only while it restarts.
    ours: Option<Flows<ScriptedUi>>,
    pub our_id: DeviceId,
    pub rng: ChaCha20Rng,
    queue: VecDeque<Msg>,
    /// Every body our signer sent, in order.
    pub ours_sent: Vec<DeviceSendBody>,
    /// What the app told its user.
    pub app_saw: Vec<CoordinatorToUserMessage>,
    pub signatures: BTreeMap<SignSessionId, Vec<Signature>>,
    /// Backups the stand-ins showed their users.
    pub stand_in_backups: BTreeMap<DeviceId, BackupWords>,
    /// Our signer asked to be erased.
    pub erase_confirmed: bool,
    /// Why the app refused messages from the signers.
    pub app_refused: Vec<String>,
    /// The nonce each sign request asked our signer to use: (session, stream, index).
    pub nonces_asked_of_ours: Vec<(SignSessionId, NonceStreamId, u32)>,
}

impl Net {
    pub fn new(ours: Flows<ScriptedUi>, n_stand_ins: usize) -> Self {
        let mut rng = ChaCha20Rng::from_seed([3; 32]);
        let stand_ins = (0..n_stand_ins)
            .map(|_| FrostSigner::new_random(&mut rng, 8))
            .map(|signer| (signer.device_id(), signer))
            .collect();
        Net {
            app: FrostCoordinator::new(),
            stand_ins,
            our_id: ours.device_id(),
            ours: Some(ours),
            rng,
            queue: VecDeque::new(),
            ours_sent: vec![],
            app_saw: vec![],
            signatures: BTreeMap::new(),
            stand_in_backups: BTreeMap::new(),
            erase_confirmed: false,
            app_refused: vec![],
            nonces_asked_of_ours: vec![],
        }
    }

    pub fn ours(&mut self) -> &mut Flows<ScriptedUi> {
        self.ours.as_mut().expect("our signer is running")
    }

    /// Stops our signer, letting go of its state directory.
    pub fn stop_ours(&mut self) {
        self.ours = None;
    }

    /// Stops our signer, then starts it again from what is on disk at `path`, as a process
    /// restart would. The old one goes first: it holds the state directory's lock.
    pub fn restart_ours(&mut self, path: &Path, ui: &ScriptedUi) {
        self.ours = None;
        self.ours = Some(super::reopen_signer(path, ui));
    }

    pub fn stand_in_ids(&self) -> Vec<DeviceId> {
        self.stand_ins.keys().copied().collect()
    }

    /// Sends `body` straight to our signer, as the app's comms layer does for non-core bodies.
    pub fn tell_ours(&mut self, body: CoordinatorSendBody) {
        let actions = self.ours().handle(body).unwrap();
        self.take_actions(actions);
        self.run();
    }

    pub fn send(&mut self, sends: impl IntoIterator<Item = CoordinatorSend>) {
        for send in sends {
            self.app_send(send);
        }
        self.run();
    }

    /// Delivers every message until all go quiet, our signer's user included.
    pub fn run(&mut self) {
        loop {
            while let Some(msg) = self.queue.pop_front() {
                self.deliver(msg);
            }
            if !self.ours().ui().will_answer() && !self.ours().busy() {
                return;
            }
            let answered = self.ours().poll().unwrap();
            self.take_actions(answered);
        }
    }

    /// Keygen over `devices`, with every signer's user confirming. Returns the access structure.
    pub fn keygen(&mut self, devices: Vec<DeviceId>, threshold: u16) -> Option<AccessStructureRef> {
        self.keygen_for(purpose(), devices, threshold)
    }

    pub fn keygen_for(
        &mut self,
        purpose: KeyPurpose,
        devices: Vec<DeviceId>,
        threshold: u16,
    ) -> Option<AccessStructureRef> {
        let name = "Savings".to_string();
        let begin = BeginKeygen::new(devices, threshold, name, purpose, &mut self.rng);
        let send = self.app.begin_keygen(begin, &mut self.rng).unwrap();
        self.send(send);
        self.app
            .iter_access_structures()
            .next()
            .map(|a| a.access_structure_ref())
    }

    pub fn replenish_nonces(&mut self, devices: &BTreeSet<DeviceId>) {
        let request = self
            .app
            .maybe_request_nonce_replenishment(devices, 4, &mut self.rng);
        self.send(request);
    }

    /// Starts signing `task` and asks every signer in `signers` for its shares.
    pub fn sign(
        &mut self,
        access_structure_ref: AccessStructureRef,
        task: WireSignTask,
        signers: &BTreeSet<DeviceId>,
    ) -> SignSessionId {
        let session = self
            .app
            .start_sign(access_structure_ref, task, signers, &mut self.rng)
            .unwrap();
        for &signer in signers {
            let request = self.app.request_device_sign(session, signer, APP_KEY);
            self.send(request);
        }
        session
    }

    pub fn entered_backups(&self) -> Vec<PhysicalBackupPhase> {
        self.app_saw
            .iter()
            .filter_map(|seen| match seen {
                CoordinatorToUserMessage::Restoration(
                    ToUserRestoration::PhysicalBackupEntered(phase),
                ) => Some(**phase),
                _ => None,
            })
            .collect()
    }

    fn app_send(&mut self, send: CoordinatorSend) {
        match send {
            CoordinatorSend::ToDevice {
                message,
                destinations,
            } => {
                for to in destinations {
                    self.queue.push_back(Msg::ToDevice(to, message.clone()));
                }
            }
            CoordinatorSend::ToUser(message) => self.app_user_sees(message),
        }
    }

    fn deliver(&mut self, msg: Msg) {
        match msg {
            Msg::ToDevice(to, message) if to == self.our_id => {
                self.note_nonce_asked(&message);
                let actions = self
                    .ours()
                    .handle(CoordinatorSendBody::Core(message))
                    .unwrap();
                self.take_actions(actions);
            }
            Msg::ToDevice(to, message) => self.stand_in_receives(to, message),
            Msg::FromDevice(from, message) => match self.app.recv_device_message(from, message) {
                Ok(sends) => self.app_send_all(sends),
                Err(e) => self.app_refused.push(e.to_string()),
            },
        }
    }

    fn note_nonce_asked(&mut self, message: &CoordinatorToDeviceMessage) {
        if let CoordinatorToDeviceMessage::Signing(CoordinatorSigning::RequestSign(request)) =
            message
        {
            let session = request.group_sign_req.session_id();
            let nonces = request.device_sign_req.nonces;
            let asked = (session, nonces.stream_id, nonces.index);
            self.nonces_asked_of_ours.push(asked);
        }
    }

    fn take_actions(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Send(DeviceSendBody::Core(message)) => {
                    self.ours_sent.push(DeviceSendBody::Core(message.clone()));
                    self.queue.push_back(Msg::FromDevice(self.our_id, message));
                }
                Action::Send(body) => self.ours_sent.push(body),
                Action::Erase => self.erase_confirmed = true,
            }
        }
    }

    /// The app's user goes along with everything, as in `frostsnap_core`'s tests.
    fn app_user_sees(&mut self, message: CoordinatorToUserMessage) {
        if let CoordinatorToUserMessage::KeyGen {
            keygen_id,
            inner:
                CoordinatorToUserKeyGenMessage::KeyGenAck {
                    all_acks_received: true,
                    ..
                },
        } = &message
        {
            let finalize = self.app.finalize_keygen(*keygen_id, APP_KEY, &mut self.rng);
            self.app_send_all(finalize.unwrap());
        }
        if let CoordinatorToUserMessage::Signing(CoordinatorToUserSigningMessage::Signed {
            session_id,
            signatures,
        }) = &message
        {
            let decoded = signatures.iter().map(|s| s.into_decoded().unwrap());
            self.signatures.insert(*session_id, decoded.collect());
        }
        self.app_saw.push(message);
    }

    fn app_send_all(&mut self, sends: impl IntoIterator<Item = CoordinatorSend>) {
        for send in sends {
            self.app_send(send);
        }
    }

    /// A Frostsnap device whose user confirms everything.
    fn stand_in_receives(&mut self, to: DeviceId, message: CoordinatorToDeviceMessage) {
        let signer = self.stand_ins.get_mut(&to).unwrap();
        let sends = signer
            .recv_coordinator_message(message, &mut self.rng)
            .unwrap();
        let mut sends = VecDeque::from(sends);
        while let Some(send) = sends.pop_front() {
            match send {
                DeviceSend::ToCoordinator(message) => {
                    self.queue.push_back(Msg::FromDevice(to, *message))
                }
                DeviceSend::ToUser(message) => sends.extend(self.stand_in_user(to, *message)),
            }
        }
    }

    fn stand_in_user(&mut self, id: DeviceId, message: DeviceToUserMessage) -> Vec<DeviceSend> {
        let signer = self.stand_ins.get_mut(&id).unwrap();
        let mut prf = DeviceSecret::from_bytes(STAND_IN_PRF);
        match message {
            DeviceToUserMessage::CheckKeyGen { phase } => signer
                .keygen_ack(*phase, &mut prf, &mut self.rng)
                .unwrap()
                .into_iter()
                .collect(),
            DeviceToUserMessage::SignatureRequest { phase } => {
                signer.sign_ack(*phase, &mut prf).unwrap()
            }
            DeviceToUserMessage::NonceJobs(mut batch) => {
                batch.run_until_finished(&mut prf);
                let segments = batch.into_segments();
                vec![DeviceSend::ToCoordinator(Box::new(
                    DeviceToCoordinatorMessage::Signing(DeviceSigning::NonceResponse { segments }),
                ))]
            }
            DeviceToUserMessage::Restoration(restoration) => match *restoration {
                DeviceRestoration::DisplayBackup { phase, .. } => {
                    let backup = phase.decrypt_to_backup(&mut prf).unwrap();
                    self.stand_in_backups.insert(id, backup);
                    vec![]
                }
                DeviceRestoration::ConsolidateBackup(phase) => signer
                    .finish_consolidation(&mut prf, phase, &mut self.rng)
                    .into_iter()
                    .collect(),
                _ => vec![],
            },
            _ => vec![],
        }
    }
}

pub fn purpose() -> KeyPurpose {
    KeyPurpose::Bitcoin(bitcoin::Network::Signet)
}
