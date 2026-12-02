//! The protocol v1 handshake and message loop, against the real `UsbSerialManager` where it can
//! show the rule, and against a hand-driven app where the rule is about exact frames or timing.

mod common;

use common::ui::{ScriptedUi, Shown};
use common::wire::{FakeSerial, Wire};
use frostsnap_coordinator::frostsnap_comms::signer_protocol::SIGNER_PROTOCOL_V1;
use frostsnap_coordinator::frostsnap_comms::{
    genuine_check, CommsMisc, CoordinatorSendBody, CoordinatorSendMessage,
    CoordinatorUpgradeMessage, Destination, DeviceName, DeviceSendBody, Downstream,
    GenuineChallenge, NameCommand, ReceiveSerial, Sha256Digest,
};
use frostsnap_coordinator::frostsnap_comms::{Upstream, BINCODE_CONFIG};
use frostsnap_coordinator::frostsnap_core::message::{
    CoordinatorRestoration, CoordinatorToDeviceMessage, DeviceRestoration,
    DeviceToCoordinatorMessage,
};
use frostsnap_coordinator::frostsnap_core::{bincode, DeviceId};
use frostsnap_coordinator::signer_identity::SignerIdentity;
use frostsnap_coordinator::{DeviceChange, UsbSerialManager};
use signer_core::identity;
use signer_core::session::{Session, StepOutcome};
use std::time::{Duration, Instant};

type TestSession = Session<common::wire::SignerEnd, ScriptedUi>;

fn session(wire: &Wire, name: Option<&str>) -> (tempfile::TempDir, TestSession, ScriptedUi) {
    let parent = tempfile::tempdir().unwrap();
    let (_, flows, ui) = common::new_signer(parent.path(), name);
    let session = Session::new(wire.signer_end(), flows, identity::announcement());
    (parent, session, ui)
}

/// Lets the app and the signer take turns, in place of their two processes.
fn pump(manager: &mut UsbSerialManager, session: &mut TestSession) -> Vec<DeviceChange> {
    let mut changes = vec![];
    for _ in 0..20 {
        changes.extend(manager.poll_ports());
        session.step().unwrap();
    }
    changes
}

/// Pumps until `id` has connected, or for at most `limit`.
fn pump_until_connected(
    manager: &mut UsbSerialManager,
    session: &mut TestSession,
    id: DeviceId,
    limit: Duration,
) -> Vec<DeviceChange> {
    let started = Instant::now();
    let mut changes = vec![];
    while connections(&changes, id) == 0 && started.elapsed() < limit {
        changes.extend(pump(manager, session));
    }
    changes
}

fn steps(session: &mut TestSession, n: usize) {
    for _ in 0..n {
        session.step().unwrap();
    }
}

fn connections(changes: &[DeviceChange], id: DeviceId) -> usize {
    let connected =
        |c: &&DeviceChange| matches!(c, DeviceChange::Connected { id: c, .. } if *c == id);
    changes.iter().filter(connected).count()
}

fn bodies(frames: Vec<ReceiveSerial<Downstream>>) -> Vec<DeviceSendBody> {
    frames
        .into_iter()
        .map(|frame| match frame {
            ReceiveSerial::Message(message) => message.body.decode().unwrap(),
            other => panic!("expected a message, got {other:?}"),
        })
        .collect()
}

/// Has the hand-driven app open the handshake and checks the signer's exact reply.
fn reply_to_magic_bytes(wire: &Wire, session: &mut TestSession) {
    wire.app_sends_magic_bytes();
    steps(session, 3);
    let frames = wire.app_reads();
    assert!(
        matches!(frames[0], ReceiveSerial::MagicBytes(_)),
        "{frames:?}"
    );
    let announced = bodies(frames[1..].to_vec());
    assert!(
        matches!(&announced[..], [DeviceSendBody::AnnounceSigner(a)] if *a == identity::announcement()),
        "{announced:?}"
    );
}

#[test]
fn registers_after_ack_and_name() {
    let wire = Wire::default();
    let (_dir, mut session, _ui) = session(&wire, Some("Bob"));
    let id = session.device_id();
    let mut manager = UsbSerialManager::new(Box::new(FakeSerial::new(&wire)));

    let changes = pump(&mut manager, &mut session);
    let identity = manager.identity_for_device(id).expect("announced");
    let SignerIdentity::ThirdParty(announcement) = identity else {
        panic!("not a third-party signer: {identity:?}");
    };
    assert_eq!(announcement.protocol, SIGNER_PROTOCOL_V1);
    assert_eq!(announcement.maker, "OpenFROST");
    assert_eq!(announcement.model, "Reference Signer");
    assert_eq!(announcement.software_version, env!("CARGO_PKG_VERSION"));
    assert!(changes.iter().any(
        |c| matches!(c, DeviceChange::NameChange { id: n, name } if *n == id && name == "Bob")
    ));

    manager.accept_device_name(id, "Bob".into());
    let changes = pump(&mut manager, &mut session);
    assert!(changes.iter().any(
        |c| matches!(c, DeviceChange::Registered { id: r, name } if *r == id && name == "Bob")
    ));
}

#[test]
fn tells_its_owner_whether_the_app_is_connected_and_the_name() {
    let wire = Wire::default();
    let (_dir, mut session, _ui) = session(&wire, Some("Bob"));
    let id = session.device_id();
    assert!(!session.connected());
    assert_eq!(
        session.name().map(|n| n.to_string()).as_deref(),
        Some("Bob")
    );

    reply_to_magic_bytes(&wire, &mut session);
    assert!(!session.connected(), "not before the ack");
    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session, 3);
    assert!(session.connected());

    // After the ack, the app's magic bytes mean the app restarted the handshake.
    wire.app_sends_magic_bytes();
    steps(&mut session, 3);
    assert!(!session.connected(), "a new handshake");
}

#[test]
fn a_new_signer_asks_for_a_name() {
    let wire = Wire::default();
    let (_dir, mut session, _ui) = session(&wire, None);
    let id = session.device_id();
    let mut manager = UsbSerialManager::new(Box::new(FakeSerial::new(&wire)));

    let changes = pump(&mut manager, &mut session);
    assert!(changes
        .iter()
        .any(|c| matches!(c, DeviceChange::NeedsName { id: n } if *n == id)));
}

#[test]
fn waits_for_ack_before_naming() {
    let wire = Wire::default();
    let (_dir, mut session, _ui) = session(&wire, None);
    let id = session.device_id();

    reply_to_magic_bytes(&wire, &mut session);
    steps(&mut session, 20);
    assert!(wire.app_reads().is_empty(), "nothing before the ack");

    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session, 3);
    let sent = bodies(wire.app_reads());
    assert!(matches!(&sent[..], [DeviceSendBody::NeedName]), "{sent:?}");
}

#[test]
fn shows_app_too_old_after_5s_without_ack() {
    let wire = Wire::default();
    let (_dir, mut session, ui) = session(&wire, None);
    let started = Instant::now();
    reply_to_magic_bytes(&wire, &mut session);

    while started.elapsed() < Duration::from_millis(4_500) {
        session.step().unwrap();
    }
    assert!(!ui.shown().contains(&Shown::AppTooOld), "too early");
    while started.elapsed() < Duration::from_millis(5_300) {
        session.step().unwrap();
    }
    assert_eq!(ui.shown(), [Shown::AppTooOld]);
    assert!(wire.app_reads().is_empty(), "still nothing sent");
}

#[test]
fn in_flight_magic_bytes_are_tolerated_then_the_handshake_starts_over() {
    let wire = Wire::default();
    let (_dir, mut session, _ui) = session(&wire, None);
    reply_to_magic_bytes(&wire, &mut session);

    for _ in 0..10 {
        wire.app_sends_magic_bytes();
    }
    steps(&mut session, 3);
    assert!(
        wire.app_reads().is_empty(),
        "ten crossing in flight are noise"
    );

    reply_to_magic_bytes(&wire, &mut session);
}

#[test]
fn resyncs_after_garbage_and_decode_error() {
    let wire = Wire::default();
    let (_dir, mut session, ui) = session(&wire, Some("Bob"));
    let id = session.device_id();
    let fake_serial = FakeSerial::new(&wire);
    let mut manager = UsbSerialManager::new(Box::new(fake_serial.clone()));
    wire.app_writes(&[0x13, 0x37, 0xff, 0x5d]);
    assert_eq!(connections(&pump(&mut manager, &mut session), id), 1);

    // The app dies mid-frame and a new one opens the port: its magic bytes arrive out of frame,
    // the field report behind upstream PR #689.
    let usb = manager.usb_sender();
    usb.update_name_preview(id, DeviceName::try_from("Eve").unwrap());
    pump(&mut manager, &mut session);
    wire.app_writes(&[0x01, 0x01, 0x01]);
    fake_serial.set_plugged(false);
    pump(&mut manager, &mut session);
    fake_serial.set_plugged(true);
    // Up to the second a half-received frame is given, or sooner if the bytes stop decoding.
    let changes = pump_until_connected(&mut manager, &mut session, id, Duration::from_secs(3));

    assert_eq!(connections(&changes, id), 1, "{changes:?}");
    assert_eq!(
        ui.shown().last(),
        Some(&Shown::Dismiss),
        "dropped the preview"
    );
}

#[test]
fn an_invalid_frame_kind_resets_quietly() {
    let wire = Wire::default();
    let (_dir, mut session, _ui) = session(&wire, None);
    let id = session.device_id();
    reply_to_magic_bytes(&wire, &mut session);
    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session, 3);
    wire.app_reads();

    wire.app_writes(&[0x0d]);
    wire.app_sends(id, held_shares_request());
    steps(&mut session, 5);
    assert!(wire.app_reads().is_empty(), "out of frame: says nothing");

    reply_to_magic_bytes(&wire, &mut session);
}

#[test]
fn restarts_on_app_magic_bytes_after_ack() {
    let wire = Wire::default();
    let (_dir, mut session, ui) = session(&wire, None);
    let id = session.device_id();
    let fake_serial = FakeSerial::new(&wire);
    let mut manager = UsbSerialManager::new(Box::new(fake_serial.clone()));
    pump(&mut manager, &mut session);
    manager
        .usb_sender()
        .update_name_preview(id, DeviceName::try_from("Eve").unwrap());
    pump(&mut manager, &mut session);
    assert!(ui.shown().contains(&Shown::NamePreview("Eve".into())));

    fake_serial.set_plugged(false);
    pump(&mut manager, &mut session);
    fake_serial.set_plugged(true);
    let changes = pump(&mut manager, &mut session);

    assert_eq!(connections(&changes, id), 1, "announced again");
    assert!(changes
        .iter()
        .any(|c| matches!(c, DeviceChange::NeedsName { id: n } if *n == id)));
    assert_eq!(
        ui.shown().last(),
        Some(&Shown::Dismiss),
        "dropped the preview"
    );
}

#[test]
fn frostsnap_only_and_unreadable_messages_are_ignored() {
    let wire = Wire::default();
    let (_dir, mut session, ui) = session(&wire, None);
    let id = session.device_id();
    reply_to_magic_bytes(&wire, &mut session);
    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session, 3);
    wire.app_reads();

    for body in frostsnap_only() {
        wire.app_sends(id, body.clone());
        // Forwarded by a Frostsnap device the signer is chained behind, as it came: to everyone.
        wire.app_sends_frame(ReceiveSerial::Message(
            CoordinatorSendMessage {
                target_destinations: Destination::All,
                message_body: body,
            }
            .into(),
        ));
    }
    wire.app_writes(&undecodable_encaps_for(id));
    wire.app_sends(DeviceId([2; 33]), held_shares_request());
    steps(&mut session, 5);
    assert!(wire.app_reads().is_empty());
    assert!(ui.shown().is_empty());

    wire.app_sends(id, held_shares_request());
    steps(&mut session, 3);
    assert!(matches!(
        &bodies(wire.app_reads())[..],
        [DeviceSendBody::Core(
            DeviceToCoordinatorMessage::Restoration(DeviceRestoration::HeldShares2(_))
        )]
    ));
}

fn held_shares_request() -> CoordinatorSendBody {
    CoordinatorSendBody::Core(CoordinatorToDeviceMessage::Restoration(
        CoordinatorRestoration::RequestHeldShares,
    ))
}

fn frostsnap_only() -> Vec<CoordinatorSendBody> {
    let challenge = GenuineChallenge([7; 32]);
    vec![
        CoordinatorSendBody::Upgrade(CoordinatorUpgradeMessage::PrepareUpgrade2 {
            size: 1024,
            firmware_digest: Sha256Digest([1; 32]),
        }),
        CoordinatorSendBody::Upgrade(CoordinatorUpgradeMessage::EnterUpgradeMode),
        CoordinatorSendBody::GenuineCheck(
            genuine_check::CoordinatorMessage::RequestFactoryAttestation { challenge },
        ),
        CoordinatorSendBody::_LegacyChallenge(Box::new(challenge)),
        CoordinatorSendBody::Naming(NameCommand::_Prompt(DeviceName::try_from("Old").unwrap())),
    ]
}

/// A message for `id` whose `EncapsV0` body is a `CoordinatorSendBody` variant this build
/// doesn't know.
fn undecodable_encaps_for(id: DeviceId) -> Vec<u8> {
    let mut frame = vec![0x01, 0x01, 0x01];
    frame.extend(id.0);
    frame.extend([0x05, 0x01, 0x7f]);
    frame
}

#[test]
fn erase_confirms_then_resets_and_hands_back_the_link() {
    let wire = Wire::default();
    let parent = tempfile::tempdir().unwrap();
    let (path, flows, ui) = common::new_signer(parent.path(), Some("Bob"));
    ui.otherwise(Some(signer_core::ui::Answer::Confirm));
    let mut session = Session::new(wire.signer_end(), flows, identity::announcement());
    let id = session.device_id();
    reply_to_magic_bytes(&wire, &mut session);
    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session, 3);
    wire.app_reads();

    wire.app_sends(id, CoordinatorSendBody::DataErase);
    let mut outcome = StepOutcome::Continue;
    for _ in 0..5 {
        outcome = session.step().unwrap();
        if outcome == StepOutcome::Erase {
            break;
        }
    }
    assert_eq!(outcome, StepOutcome::Erase);
    assert!(wire.app_reads().is_empty(), "nothing before the erase");
    let _link: common::wire::SignerEnd = session.erase().unwrap();

    assert!(!path.exists());
    let frames = wire.app_reads();
    assert!(matches!(frames[1], ReceiveSerial::Reset), "{frames:?}");
    let confirmed = bodies(frames[..1].to_vec());
    assert!(matches!(
        &confirmed[..],
        [DeviceSendBody::Misc(CommsMisc::EraseConfirmed)]
    ));
}

/// A big frame on a slow link arrives over more than a second. Only a second with no new byte
/// counts as out of frame, like the timeout in Frostsnap firmware's byte reader.
#[test]
fn a_frame_that_keeps_arriving_is_never_out_of_frame() {
    let wire = Wire::default();
    let (_dir, mut session, _ui) = session(&wire, None);
    let id = session.device_id();
    reply_to_magic_bytes(&wire, &mut session);
    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session, 3);
    wire.app_reads();

    let message = CoordinatorSendMessage::to(id, held_shares_request());
    let frame: ReceiveSerial<Upstream> = ReceiveSerial::Message(message.into());
    let frame = bincode::encode_to_vec(frame, BINCODE_CONFIG).unwrap();
    for chunk in frame.chunks(frame.len() / 3 + 1) {
        wire.app_writes(chunk);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(600) {
            session.step().unwrap();
        }
    }
    let sent = bodies(wire.app_reads());
    assert!(
        matches!(
            &sent[..],
            [DeviceSendBody::Core(
                DeviceToCoordinatorMessage::Restoration(DeviceRestoration::HeldShares2(_))
            )]
        ),
        "{sent:?}"
    );
}
