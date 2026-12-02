//! A nonce is never used twice: across a crash, a restored older state directory, or a copied
//! state directory. Each test collects every (stream, index) the app asks our signer to sign with,
//! and checks no two different signing sessions share a nonce.
//!
//! The restore and copy tests are ignored: with `frostsnap_core` as it is, a signer started from
//! an older or copied state directory can be led by an honest app to sign with a nonce it has
//! used. The signer can't start on fresh nonce streams by itself, because the app names the
//! streams and keeps the ones it has cached. That needs the upstream change in frostsnap#694.

mod common;

use common::net::Net;
use common::scenario::*;
use frostsnap_coordinator::frostsnap_comms::CoordinatorSendBody;
use frostsnap_coordinator::frostsnap_core::nonce_stream::NonceStreamId;
use frostsnap_coordinator::frostsnap_core::{AccessStructureRef, SignSessionId};
use signer_core::flows::Action;
use signer_core::ui::Answer;
use std::collections::BTreeMap;
use std::path::Path;

/// Signs a test message with a stand-in and our signer, and checks it worked.
fn sign(net: &mut Net, wallet: AccessStructureRef, message: &str) -> SignSessionId {
    let signers = signers(net);
    let session = net.sign(wallet, test_message(message), &signers);
    assert!(
        net.signatures.contains_key(&session),
        "{message:?} was signed"
    );
    session
}

/// Every (stream, index) asked of our signer by more than one signing session.
fn reused(asked: &[(SignSessionId, NonceStreamId, u32)]) -> Vec<(NonceStreamId, u32)> {
    let mut sessions: BTreeMap<(NonceStreamId, u32), Vec<SignSessionId>> = BTreeMap::new();
    for &(session, stream, index) in asked {
        let users = sessions.entry((stream, index)).or_default();
        if !users.contains(&session) {
            users.push(session);
        }
    }
    let reused = sessions.into_iter().filter(|(_, users)| users.len() > 1);
    reused.map(|(nonce, _)| nonce).collect()
}

/// Our signer starts again from what is on disk at `path`, and the app reconnects to our signer.
/// On connect the app tops up every signer's nonces.
fn restart_ours(setup: &mut Setup, path: &Path) {
    setup.net.restart_ours(path, &setup.ui);
    let signers = signers(&setup.net);
    setup.net.replenish_nonces(&signers);
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

fn replace_dir(with: &Path, path: &Path) {
    std::fs::remove_dir_all(path).unwrap();
    copy_dir(with, path);
}

#[test]
fn crash_between_slot_write_and_send_is_safe() {
    let (mut setup, wallet) = wallet(None);
    let signers = signers(&setup.net);
    let session = setup.net.sign(wallet, test_message("first"), &signers);
    setup.ui.press(Answer::Confirm);
    let lost = setup.net.ours().poll().unwrap();
    assert!(matches!(&lost[..], [Action::Send(_)]), "the share was made");
    // The process dies here: the slot is on disk, the share never left.
    let path = setup.path.clone();
    restart_ours(&mut setup, &path);

    setup.ui.otherwise(Some(Answer::Confirm));
    let our_id = setup.net.our_id;
    let again = setup
        .net
        .app
        .request_device_sign(session, our_id, common::net::APP_KEY);
    setup.net.send(again);
    assert!(
        setup.net.signatures.contains_key(&session),
        "signed after the restart"
    );
    sign(&mut setup.net, wallet, "second");

    assert_eq!(reused(&setup.net.nonces_asked_of_ours), []);
}

#[test]
#[ignore = "fails until frostsnap#694: a restored signer re-issues nonces it has used"]
fn restored_state_never_reuses_a_nonce() {
    let (mut setup, wallet) = wallet(Some(Answer::Confirm));
    let snapshot = setup.dir.path().join("snapshot");
    sign(&mut setup.net, wallet, "one");
    copy_dir(&setup.path, &snapshot);
    sign(&mut setup.net, wallet, "two");

    let path = setup.path.clone();
    replace_dir(&snapshot, &path);
    restart_ours(&mut setup, &path);
    sign(&mut setup.net, wallet, "three");

    assert_eq!(reused(&setup.net.nonces_asked_of_ours), []);
}

#[test]
#[ignore = "fails until frostsnap#694: two copies of a signer sign from the same streams"]
fn copied_state_on_two_signers_never_shares_a_stream() {
    let (mut setup, wallet) = wallet(Some(Answer::Confirm));
    let copy = setup.dir.path().join("copy");
    copy_dir(&setup.path, &copy);

    let path = setup.path.clone();
    restart_ours(&mut setup, &path);
    sign(&mut setup.net, wallet, "from the original");
    let original_asked = setup.net.nonces_asked_of_ours.len();
    restart_ours(&mut setup, &copy);
    sign(&mut setup.net, wallet, "from the copy");

    let asked = &setup.net.nonces_asked_of_ours;
    let streams = |range: &[(SignSessionId, NonceStreamId, u32)]| -> Vec<NonceStreamId> {
        range.iter().map(|&(_, stream, _)| stream).collect()
    };
    let (original, copied) = asked.split_at(original_asked);
    let shared: Vec<_> = streams(copied)
        .into_iter()
        .filter(|stream| streams(original).contains(stream))
        .collect();
    assert_eq!(shared, [], "the copy signed from the original's streams");
    assert_eq!(reused(asked), []);
}

/// What the signer would need from `frostsnap_core` to start on fresh streams. With every slot
/// emptied, the app still asks for the streams it has cached, the signer opens them under the
/// same ids with new seeds, and the app keeps its old public nonces for them, so the signer's
/// shares stop verifying. Never a reuse, but broken: this pins why the signer can't rotate its
/// streams alone. See frostsnap#694.
#[test]
fn emptied_slots_break_signing_with_an_app_that_cached_nonces() {
    let mut setup = setup(2, Some(Answer::Confirm));
    let empty_slots = setup.dir.path().join("empty-slots");
    copy_slots(&setup.path, &empty_slots);
    let devices = everyone(&setup.net);
    let wallet = setup.net.keygen(devices.clone(), 2).unwrap();
    setup.net.replenish_nonces(&devices.into_iter().collect());
    sign(&mut setup.net, wallet, "before");
    let path = setup.path.clone();
    copy_slots(&empty_slots, &path);
    restart_ours(&mut setup, &path);

    // The first session may land on the one index the signer re-issued; the next can't.
    let signers = signers(&setup.net);
    for message in ["after", "after again"] {
        setup.net.sign(wallet, test_message(message), &signers);
    }
    let refused = setup.net.app_refused.join("; ");
    assert!(refused.contains("Invalid signature share"), "{refused}");
}

/// Copies the nonce slots of the state directory `from` into `to`.
fn copy_slots(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for slot in 0..signer_core::storage::NONCE_SLOTS {
        let name = format!("nonce-{slot}");
        std::fs::copy(from.join(&name), to.join(&name)).unwrap();
    }
}

/// Nonces are made a slice at a time between messages, as in Frostsnap firmware, so a huge
/// request can't stop the signer hearing the app, and `Cancel` stops the work.
#[test]
fn nonce_generation_never_stalls_the_signer() {
    use frostsnap_coordinator::frostsnap_core::message::signing::{
        CoordinatorSigning, OpenNonceStreams,
    };
    use frostsnap_coordinator::frostsnap_core::message::CoordinatorToDeviceMessage;
    use frostsnap_coordinator::frostsnap_core::nonce_stream::{
        CoordNonceStreamState, NonceStreamId,
    };
    let dir = tempfile::tempdir().unwrap();
    let (_path, mut flows, _ui) = common::new_signer(dir.path(), None);
    let huge = CoordNonceStreamState {
        stream_id: NonceStreamId([1; 16]),
        index: 200_000,
        remaining: 30,
    };
    let open = OpenNonceStreams {
        streams: vec![huge],
    };
    let message = CoordinatorToDeviceMessage::Signing(CoordinatorSigning::OpenNonceStreams(open));

    let started = std::time::Instant::now();
    assert!(flows
        .handle(CoordinatorSendBody::Core(message))
        .unwrap()
        .is_empty());
    assert!(flows.poll().unwrap().is_empty());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "it waited for the nonces"
    );

    let cancel = CoordinatorSendBody::Cancel;
    flows.handle(cancel).unwrap();
    assert!(!flows.busy());
    assert!(flows.poll().unwrap().is_empty());
}
