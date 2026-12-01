//! Signing a Nostr event. The signer signs the event's hash, so the id it shows must be that hash.

mod common;

use common::net::Net;
use common::scenario::*;
use common::ui::Shown;
use frostsnap_coordinator::frostsnap_comms::DeviceSendBody;
use frostsnap_coordinator::frostsnap_core::device::KeyPurpose;
use frostsnap_coordinator::frostsnap_core::nostr::UnsignedEvent;
use frostsnap_coordinator::frostsnap_core::{AccessStructureRef, WireSignTask};
use signer_core::ui::{Answer, SignSummary};

/// An event as the app would build it: its id is the hex of the hash that gets signed.
fn event(content: &str, hash: [u8; 32]) -> UnsignedEvent {
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    serde_json::from_value(serde_json::json!({
        "id": hex,
        "pubkey": "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
        "created_at": 1_700_000_000,
        "kind": 1,
        "tags": [],
        "content": content,
        "hash_bytes": hash.to_vec(),
    }))
    .unwrap()
}

fn nostr_account() -> (Setup, AccessStructureRef) {
    let mut setup = setup(2, Some(Answer::Confirm));
    let devices = everyone(&setup.net);
    let account = setup.net.keygen_for(KeyPurpose::Nostr, devices.clone(), 2);
    setup.net.replenish_nonces(&devices.into_iter().collect());
    setup.ui.clear();
    (setup, account.unwrap())
}

fn sign(net: &mut Net, account: AccessStructureRef, event: UnsignedEvent) {
    let task = WireSignTask::Nostr {
        event: Box::new(event),
    };
    let signers = signers(net);
    net.sign(account, task, &signers);
}

#[test]
fn shows_the_event_it_signs() {
    let (mut setup, account) = nostr_account();
    sign(&mut setup.net, account, event("gm", [7; 32]));

    let Some(Shown::Sign(SignSummary::Nostr { event_id, content })) =
        setup.ui.shown().into_iter().next()
    else {
        panic!("no prompt: {:?}", setup.ui.shown());
    };
    assert_eq!(
        (event_id.as_str(), content.as_str()),
        (&"07".repeat(32)[..], "gm")
    );
    assert!(sent_signature_share(&setup.net));
}

#[test]
fn refuses_an_event_whose_id_isnt_the_hash_it_signs() {
    let (mut setup, account) = nostr_account();
    let mut forged = event("gm", [7; 32]);
    forged.hash_bytes = vec![9; 32];
    sign(&mut setup.net, account, forged);

    assert!(setup.ui.shown().is_empty(), "{:?}", setup.ui.shown());
    assert!(!sent_signature_share(&setup.net));
    let noted = setup
        .net
        .ours_sent
        .iter()
        .any(|body| matches!(body, DeviceSendBody::Debug { .. }));
    assert!(noted, "the app's log hears why");
}
