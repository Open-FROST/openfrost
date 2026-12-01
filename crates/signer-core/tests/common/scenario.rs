//! Ready-made situations for the flow tests: our signer next to stand-ins, with or without a
//! wallet, and what it has sent.

use super::net::Net;
use super::ui::ScriptedUi;
use frostsnap_coordinator::frostsnap_comms::{
    CommsMisc, CoordinatorSendBody, DeviceName, DeviceSendBody, NameCommand,
};
use frostsnap_coordinator::frostsnap_core::message::{
    keygen::DeviceKeygen, signing::DeviceSigning, DeviceRestoration, DeviceToCoordinatorMessage,
};
use frostsnap_coordinator::frostsnap_core::{AccessStructureRef, DeviceId, WireSignTask};
use signer_core::ui::Answer;
use std::collections::BTreeSet;
use std::path::PathBuf;

pub struct Setup {
    pub dir: tempfile::TempDir,
    pub path: PathBuf,
    pub net: Net,
    pub ui: ScriptedUi,
}

/// Our signer, named "Pi" in the app, next to `stand_ins` Frostsnap devices. Its user gives
/// `answer` to every prompt.
pub fn setup(stand_ins: usize, answer: Option<Answer>) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let (path, flows, ui) = super::new_signer(dir.path(), None);
    ui.otherwise(answer);
    let mut net = Net::new(flows, stand_ins);
    net.tell_ours(preview("Pi"));
    Setup { dir, path, net, ui }
}

pub fn preview(name: &str) -> CoordinatorSendBody {
    CoordinatorSendBody::Naming(NameCommand::Preview(DeviceName::try_from(name).unwrap()))
}

pub fn everyone(net: &Net) -> Vec<DeviceId> {
    let mut devices = net.stand_in_ids();
    devices.push(net.our_id);
    devices
}

/// A 2-of-3 wallet over two stand-ins and our signer, with nonces ready.
pub fn wallet(answer: Option<Answer>) -> (Setup, AccessStructureRef) {
    let mut setup = setup(2, Some(Answer::Confirm));
    let devices = everyone(&setup.net);
    let wallet = setup
        .net
        .keygen(devices.clone(), 2)
        .expect("keygen finished");
    setup.net.replenish_nonces(&devices.into_iter().collect());
    setup.ui.otherwise(answer);
    setup.ui.clear();
    (setup, wallet)
}

pub fn sent_keygen_ack(net: &Net) -> bool {
    net.ours_sent.iter().any(|body| {
        matches!(
            body,
            DeviceSendBody::Core(DeviceToCoordinatorMessage::KeyGen(DeviceKeygen::Ack(_)))
        )
    })
}

pub fn sent_signature_share(net: &Net) -> bool {
    net.ours_sent.iter().any(|body| {
        matches!(
            body,
            DeviceSendBody::Core(DeviceToCoordinatorMessage::Signing(
                DeviceSigning::SignatureShare { .. }
            ))
        )
    })
}

pub fn sent_misc(net: &Net, wanted: fn(&CommsMisc) -> bool) -> bool {
    net.ours_sent
        .iter()
        .any(|body| matches!(body, DeviceSendBody::Misc(misc) if wanted(misc)))
}

pub fn signers(net: &Net) -> BTreeSet<DeviceId> {
    [net.stand_in_ids()[0], net.our_id].into()
}

pub fn test_message(message: &str) -> WireSignTask {
    WireSignTask::Test {
        message: message.into(),
    }
}

pub fn sent_physical_entered(net: &Net) -> bool {
    net.ours_sent.iter().any(|body| {
        matches!(
            body,
            DeviceSendBody::Core(DeviceToCoordinatorMessage::Restoration(
                DeviceRestoration::PhysicalEntered(_)
            ))
        )
    })
}
