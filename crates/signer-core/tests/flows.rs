//! Every v1 flow at the core-message level: `frostsnap_core`'s coordinator as the app, plain
//! `FrostSigner`s standing in for Frostsnap devices, and our signer through its flows with a
//! scripted user.

mod common;

use common::net::{purpose, Net, APP_KEY};
use common::scenario::*;
use common::ui::Shown;
use frostsnap_coordinator::frostsnap_comms::{CommsMisc, CoordinatorSendBody, DeviceSendBody};
use frostsnap_coordinator::frostsnap_core::bitcoin_transaction::{LocalSpk, TransactionTemplate};
use frostsnap_coordinator::frostsnap_core::schnorr_fun::Schnorr;
use frostsnap_coordinator::frostsnap_core::tweak::{BitcoinBip32Path, NormalIndex};
use frostsnap_coordinator::frostsnap_core::WireSignTask;
use signer_core::flows::Action;
use signer_core::signer::Signer;
use signer_core::storage::StateDir;
use signer_core::ui::{AddressSummary, Answer, Ours, OutputSummary, SignSummary};

#[test]
fn keygen_2_of_3_with_two_stand_ins() {
    let mut setup = setup(2, Some(Answer::Confirm));
    let devices = everyone(&setup.net);
    setup.net.keygen(devices, 2).expect("keygen finished");

    let Some(Shown::KeygenCheck(check)) = setup.ui.shown().into_iter().nth(1) else {
        panic!("no keygen check: {:?}", setup.ui.shown());
    };
    assert_eq!(
        (check.key_name.as_str(), check.threshold, check.signers),
        ("Savings", 2, 3)
    );
    assert_eq!(check.check_code, app_check_code(&setup.net));
    assert!(sent_keygen_ack(&setup.net));
    assert!(matches!(
        setup.net.ours_sent.last(),
        Some(DeviceSendBody::SetName { name }) if name.as_str() == "Pi"
    ));
    assert_eq!(setup.net.ours().name().map(|n| n.as_str()), Some("Pi"));

    setup.net.restart_ours(&setup.path, &setup.ui);
    let greeting = setup.net.ours().greeting();
    assert!(matches!(greeting, DeviceSendBody::SetName { name } if name.as_str() == "Pi"));
}

/// The code the app shows: the first four bytes of the keygen's session hash.
fn app_check_code(net: &Net) -> String {
    use frostsnap_coordinator::frostsnap_core::coordinator::{
        CoordinatorToUserKeyGenMessage, CoordinatorToUserMessage,
    };
    let hash = net.app_saw.iter().find_map(|seen| match seen {
        CoordinatorToUserMessage::KeyGen {
            inner: CoordinatorToUserKeyGenMessage::CheckKeyGen { session_hash, .. },
            ..
        } => Some(session_hash.0),
        _ => None,
    });
    let hash = hash.expect("the app showed a check");
    format!(
        "{:02x}{:02x} {:02x}{:02x}",
        hash[0], hash[1], hash[2], hash[3]
    )
}

#[test]
fn signs_a_transaction_and_the_signature_verifies() {
    let (mut setup, wallet) = wallet(Some(Answer::Confirm));
    let master_appkey = setup
        .net
        .app
        .get_frost_key(wallet.key_id)
        .unwrap()
        .complete_key
        .master_appkey;
    let ours = |keychain_path: BitcoinBip32Path| LocalSpk {
        master_appkey,
        bip32_path: keychain_path,
    };
    let mut tx = TransactionTemplate::new();
    let index = |i| NormalIndex::new(i).unwrap();
    tx.push_imaginary_owned_input(ours(BitcoinBip32Path::external(index(3))), sats(100_000));
    tx.push_foreign_output(bitcoin::TxOut {
        value: sats(60_000),
        script_pubkey: foreign_script(),
    });
    tx.push_owned_output(sats(20_000), ours(BitcoinBip32Path::internal(index(1))));
    tx.push_owned_output(sats(19_000), ours(BitcoinBip32Path::internal(index(2))));
    let task = WireSignTask::BitcoinTransaction(tx);
    let checked = task.clone().check(master_appkey, purpose()).unwrap();

    let session = setup.net.sign(wallet, task, &signers(&setup.net));

    let Some(Shown::Sign(SignSummary::Bitcoin {
        network,
        outputs,
        fee,
        ..
    })) = setup.ui.shown().into_iter().next()
    else {
        panic!("no signing prompt: {:?}", setup.ui.shown());
    };
    assert_eq!((network.as_str(), fee), ("signet", sats(1_000)));
    let ours_marked: Vec<_> = outputs
        .iter()
        .map(|o: &OutputSummary| (o.amount, o.ours))
        .collect();
    assert_eq!(
        ours_marked,
        [
            (sats(60_000), None),
            (sats(20_000), Some(Ours::Change)),
            (sats(19_000), Some(Ours::Change))
        ]
    );
    let signatures = setup.net.signatures.get(&session).expect("signed");
    assert!(checked.verify_final_signatures(&Schnorr::<sha2::Sha256>::verify_only(), signatures));
}

fn sats(n: u64) -> bitcoin::Amount {
    bitcoin::Amount::from_sat(n)
}

fn foreign_script() -> bitcoin::ScriptBuf {
    use bitcoin::hashes::Hash;
    bitcoin::ScriptBuf::new_p2wpkh(&bitcoin::WPubkeyHash::from_byte_array([1; 20]))
}

#[test]
fn deny_means_no_keygen_ack() {
    let mut setup = setup(2, Some(Answer::Cancel));
    let devices = everyone(&setup.net);
    assert_eq!(setup.net.keygen(devices, 2), None, "keygen can't finish");

    assert!(matches!(setup.ui.shown()[1], Shown::KeygenCheck(_)));
    assert!(!sent_keygen_ack(&setup.net));
}

#[test]
fn deny_means_no_sign_ack() {
    let (mut setup, wallet) = wallet(Some(Answer::Cancel));
    let session = setup
        .net
        .sign(wallet, test_message("pay Eve"), &signers(&setup.net));

    let shown = setup.ui.shown();
    let expected = SignSummary::Test {
        message: "pay Eve".into(),
    };
    assert_eq!(shown, [Shown::Sign(expected), Shown::Dismiss]);
    assert!(!sent_signature_share(&setup.net));
    assert!(!setup.net.signatures.contains_key(&session));
}

#[test]
fn deny_means_no_backup_shown_or_recorded() {
    let (mut setup, wallet) = wallet(Some(Answer::Cancel));
    let our_id = setup.net.our_id;
    let display = setup
        .net
        .app
        .request_device_display_backup(our_id, wallet, APP_KEY);
    setup.net.send(display.unwrap());
    assert_eq!(
        setup.ui.shown(),
        [Shown::RevealBackup("Savings".into()), Shown::Dismiss]
    );

    // Shown, then not confirmed as written down.
    setup.ui.then(Answer::Confirm).then(Answer::Cancel);
    let display = setup
        .net
        .app
        .request_device_display_backup(our_id, wallet, APP_KEY);
    setup.net.send(display.unwrap());
    assert!(matches!(setup.ui.shown()[3], Shown::ShowBackup(_)));
    assert!(!sent_misc(&setup.net, |m| matches!(
        m,
        CommsMisc::BackupRecorded
    )));
}

#[test]
fn shows_backup_then_reports_it_recorded() {
    let (mut setup, wallet) = wallet(Some(Answer::Confirm));
    let our_id = setup.net.our_id;
    let display = setup
        .net
        .app
        .request_device_display_backup(our_id, wallet, APP_KEY);
    setup.net.send(display.unwrap());

    let Some(Shown::ShowBackup(backup)) = setup.ui.shown().into_iter().nth(1) else {
        panic!("no backup shown: {:?}", setup.ui.shown());
    };
    let root = setup.net.app.root_shared_key(wallet, APP_KEY).unwrap();
    assert!(
        backup.extract_secret(&root).is_ok(),
        "the words are this share's"
    );
    assert!(sent_misc(&setup.net, |m| matches!(
        m,
        CommsMisc::BackupRecorded
    )));
}

#[test]
fn checks_a_backup_against_the_share() {
    let (mut setup, wallet) = wallet(Some(Answer::Confirm));
    let our_id = setup.net.our_id;
    let display = setup
        .net
        .app
        .request_device_display_backup(our_id, wallet, APP_KEY);
    setup.net.send(display.unwrap());
    let Some(Shown::ShowBackup(backup)) = setup.ui.shown().into_iter().nth(1) else {
        panic!("no backup shown");
    };
    let wrong: signer_core::ui::BackupWords = WRONG_BACKUP.parse().unwrap();

    for (words, matches) in [(wrong, false), (backup, true)] {
        setup.ui.then(Answer::Words(words));
        let check = setup
            .net
            .app
            .request_device_check_backup(our_id, wallet, APP_KEY);
        setup.net.send(check.unwrap());
        assert_eq!(
            setup.ui.shown().last(),
            Some(&Shown::BackupChecked(matches))
        );
        let checked = sent_misc(&setup.net, |m| matches!(m, CommsMisc::BackupChecked { .. }));
        assert_eq!(checked, matches);
    }
}

const WRONG_BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";

#[test]
fn verify_address_shows_address_and_index() {
    let (mut setup, wallet) = wallet(None);
    let index = NormalIndex::new(5).unwrap();
    let request = setup.net.app.verify_address(wallet.key_id, index).unwrap();
    setup.net.send(request);

    let master_appkey = setup
        .net
        .app
        .get_frost_key(wallet.key_id)
        .unwrap()
        .complete_key
        .master_appkey;
    let spk = LocalSpk {
        master_appkey,
        bip32_path: BitcoinBip32Path::external(index),
    }
    .spk();
    let address = bitcoin::Address::from_script(&spk, bitcoin::Network::Signet).unwrap();
    let expected = AddressSummary {
        address: address.to_string(),
        index: 5,
    };
    assert_eq!(setup.ui.shown(), [Shown::VerifyAddress(expected)]);
}

#[test]
fn erase_gives_a_new_device_id() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut flows, ui) = common::new_signer(dir.path(), Some("Pi"));
    let old_id = flows.device_id();
    ui.otherwise(Some(Answer::Confirm));

    assert!(flows
        .handle(CoordinatorSendBody::DataErase)
        .unwrap()
        .is_empty());
    assert_eq!(ui.shown(), [Shown::ConfirmErase]);
    let actions = flows.poll().unwrap();
    assert!(matches!(&actions[..], [Action::Erase]), "{actions:?}");
    let confirmed = flows.erase().unwrap();

    assert!(matches!(
        confirmed,
        DeviceSendBody::Misc(CommsMisc::EraseConfirmed)
    ));
    assert!(!path.exists());
    let state = StateDir::create(&path, common::PASSWORD).unwrap();
    let reborn = Signer::open(state).unwrap();
    assert_ne!(reborn.device_id(), old_id);
    assert!(reborn.name().is_none(), "nothing carries over");
}

#[test]
fn erase_needs_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut flows, ui) = common::new_signer(dir.path(), Some("Pi"));
    ui.otherwise(Some(Answer::Cancel));

    flows.handle(CoordinatorSendBody::DataErase).unwrap();
    assert!(flows.poll().unwrap().is_empty());
    assert_eq!(ui.shown(), [Shown::ConfirmErase, Shown::Dismiss]);
    assert!(path.exists());
}
