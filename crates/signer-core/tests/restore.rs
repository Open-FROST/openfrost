//! Moving a share into our signer from its backup words: the app's "restore wallet" flow, with
//! the entered backup saved in the signer's log until the wallet is restored and the share
//! consolidated.

mod common;

use common::net::{purpose, Net, APP_KEY};
use common::scenario::*;
use common::ui::Shown;
use frostsnap_coordinator::frostsnap_core::bincode;
use frostsnap_coordinator::frostsnap_core::coordinator::restoration::{
    RecoverShare, ToUserRestoration,
};
use frostsnap_coordinator::frostsnap_core::coordinator::{
    CoordinatorToUserMessage, FrostCoordinator,
};
use frostsnap_coordinator::frostsnap_core::device::restoration::RestorationMutation;
use frostsnap_coordinator::frostsnap_core::device::Mutation;
use frostsnap_coordinator::frostsnap_core::schnorr_fun::Schnorr;
use frostsnap_coordinator::frostsnap_core::{
    AccessStructureRef, DeviceId, EnterPhysicalId, RestorationId,
};
use signer_core::storage::{Record, StateDir};
use signer_core::ui::{Answer, BackupWords};
use std::collections::BTreeSet;

/// A 2-of-3 wallet over three stand-ins, and the backup the third one showed.
fn wallet_on_stand_ins(answer: Option<Answer>) -> (Setup, AccessStructureRef, BackupWords) {
    let mut setup = setup(3, answer);
    let stand_ins = setup.net.stand_in_ids();
    let wallet = setup
        .net
        .keygen(stand_ins.clone(), 2)
        .expect("keygen finished");
    let display = setup
        .net
        .app
        .request_device_display_backup(stand_ins[2], wallet, APP_KEY);
    setup.net.send(display.unwrap());
    let backup = setup.net.stand_in_backups[&stand_ins[2]].clone();
    (setup, wallet, backup)
}

/// The app forgets the wallet and starts restoring the wallet.
fn start_restoring(net: &mut Net) -> RestorationId {
    net.app = FrostCoordinator::new();
    let restoration = RestorationId::new(&mut net.rng);
    net.app
        .start_restoring_key("Savings".into(), Some(2), purpose(), restoration);
    restoration
}

fn ask_ours_to_enter_backup(net: &mut Net) {
    let enter = EnterPhysicalId::new(&mut net.rng);
    let request = net
        .app
        .tell_device_to_load_physical_backup(enter, net.our_id);
    net.send(request);
}

/// A stand-in tells the app the share it holds, and the app adds it to the restoration.
fn add_stand_in_share(net: &mut Net, stand_in: DeviceId, restoration: RestorationId) {
    let request = net.app.request_held_shares(stand_in);
    net.send(request);
    let held_share = net.app_saw.iter().rev().find_map(|seen| match seen {
        CoordinatorToUserMessage::Restoration(ToUserRestoration::GotHeldShares {
            shares, ..
        }) => shares.first().cloned(),
        _ => None,
    });
    let recover = RecoverShare {
        held_by: stand_in,
        held_share: held_share.expect("the stand-in holds a share"),
    };
    let added = net
        .app
        .add_recovery_share_to_restoration(restoration, &recover, APP_KEY);
    added.unwrap();
}

#[test]
fn restore_from_backup_then_sign() {
    let (mut setup, wallet, backup) = wallet_on_stand_ins(Some(Answer::Confirm));
    let restoration = start_restoring(&mut setup.net);
    setup.net.tell_ours(preview("Pi"));
    setup.ui.then(Answer::Words(backup.clone()));
    ask_ours_to_enter_backup(&mut setup.net);
    let entered = setup.net.entered_backups()[0];
    let save = setup
        .net
        .app
        .tell_device_to_save_physical_backup(entered, restoration);
    setup.net.send(save);
    let stand_in = setup.net.stand_in_ids()[0];
    add_stand_in_share(&mut setup.net, stand_in, restoration);

    let restored = setup
        .net
        .app
        .finish_restoring(restoration, APP_KEY, &mut setup.net.rng);
    assert_eq!(restored.unwrap(), wallet);
    let our_id = setup.net.our_id;
    for pending in setup.net.app.pending_physical_consolidations(our_id) {
        let consolidate = setup
            .net
            .app
            .consolidate_pending_physical_backups(our_id, pending, APP_KEY);
        setup.net.send(consolidate.unwrap());
    }
    assert!(setup
        .net
        .app
        .pending_physical_consolidations(our_id)
        .is_empty());
    let shown = setup.ui.shown();
    assert!(shown.iter().any(|s| matches!(s, Shown::BackupSaved(_))));

    let signers: BTreeSet<_> = [stand_in, our_id].into();
    setup.net.replenish_nonces(&signers);
    let task = test_message("restored");
    let session = setup.net.sign(wallet, task.clone(), &signers);
    let master_appkey = setup
        .net
        .app
        .get_frost_key(wallet.key_id)
        .unwrap()
        .complete_key
        .master_appkey;
    let checked = task.check(master_appkey, purpose()).unwrap();
    let signatures = setup.net.signatures.get(&session).expect("signed");
    assert!(checked.verify_final_signatures(&Schnorr::<sha2::Sha256>::verify_only(), signatures));
    setup.net.stop_ours();
    assert_backup_not_on_disk(&setup, &backup);
}

/// The backup sat in the log, in plain form inside its record, between entry and consolidation.
fn assert_backup_not_on_disk(setup: &Setup, backup: &BackupWords) {
    let words = backup.to_string();
    let encoded = bincode::encode_to_vec(backup, bincode::config::standard()).unwrap();
    for entry in std::fs::read_dir(&setup.path).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        for secret in [words.as_bytes(), &encoded[..]] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret));
        }
    }
    let state = StateDir::open(&setup.path, common::PASSWORD).unwrap();
    let saved_backup = state.records().iter().any(|record| {
        matches!(
            record,
            Record::Core(Mutation::Restoration(RestorationMutation::Save2(_)))
        )
    });
    assert!(saved_backup, "the backup was saved, sealed");
}

#[test]
fn deny_means_no_backup_saved() {
    let (mut setup, _wallet, _backup) = wallet_on_stand_ins(Some(Answer::Confirm));
    start_restoring(&mut setup.net);
    setup.ui.otherwise(Some(Answer::Cancel));
    ask_ours_to_enter_backup(&mut setup.net);

    assert_eq!(setup.ui.shown().last(), Some(&Shown::Dismiss));
    assert!(!sent_physical_entered(&setup.net));
    assert!(setup.net.entered_backups().is_empty());
    setup.net.stop_ours();
    let state = StateDir::open(&setup.path, common::PASSWORD).unwrap();
    assert!(state.records().iter().all(|r| matches!(r, Record::Name(_))));
}

/// Consolidation runs without asking and ends on the idle screen, as on Frostsnap devices. A
/// prompt it takes down is gone: a button pressed for it afterwards has no effect.
#[test]
fn a_prompt_taken_down_by_consolidation_is_gone() {
    let (mut setup, _wallet, backup) = wallet_on_stand_ins(Some(Answer::Confirm));
    let restoration = start_restoring(&mut setup.net);
    setup.ui.then(Answer::Words(backup));
    ask_ours_to_enter_backup(&mut setup.net);
    let entered = setup.net.entered_backups()[0];
    let save = setup
        .net
        .app
        .tell_device_to_save_physical_backup(entered, restoration);
    setup.net.send(save);
    let stand_in = setup.net.stand_in_ids()[0];
    add_stand_in_share(&mut setup.net, stand_in, restoration);
    setup
        .net
        .app
        .finish_restoring(restoration, APP_KEY, &mut setup.net.rng)
        .unwrap();

    setup.ui.otherwise(None);
    setup
        .net
        .tell_ours(frostsnap_coordinator::frostsnap_comms::CoordinatorSendBody::DataErase);
    assert_eq!(setup.ui.shown().last(), Some(&Shown::ConfirmErase));
    let our_id = setup.net.our_id;
    for pending in setup.net.app.pending_physical_consolidations(our_id) {
        let consolidate = setup
            .net
            .app
            .consolidate_pending_physical_backups(our_id, pending, APP_KEY);
        setup.net.send(consolidate.unwrap());
    }
    assert_eq!(setup.ui.shown().last(), Some(&Shown::Dismiss));

    setup.ui.press(Answer::Confirm);
    setup.net.run();
    assert!(!setup.net.erase_confirmed);
}
