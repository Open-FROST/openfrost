//! `Cancel` from the app dismisses whatever is on screen, and a button pressed as it goes has
//! no effect.

mod common;

use common::net::APP_KEY;
use common::scenario::*;
use common::ui::Shown;
use frostsnap_coordinator::frostsnap_comms::{CommsMisc, CoordinatorSendBody};
use frostsnap_coordinator::frostsnap_core::tweak::NormalIndex;
use frostsnap_coordinator::frostsnap_core::EnterPhysicalId;
use signer_core::ui::Answer;

/// The app cancels, then the user presses `late` on the prompt that was showing.
fn cancel_then_press(setup: &mut Setup, late: Answer) {
    setup.net.tell_ours(CoordinatorSendBody::Cancel);
    assert_eq!(
        setup.ui.shown().last(),
        Some(&Shown::Dismiss),
        "{:?}",
        setup.ui.shown()
    );
    let sent_before = setup.net.ours_sent.len();
    setup.ui.press(late);
    setup.net.run();
    assert_eq!(
        setup.net.ours_sent.len(),
        sent_before,
        "the late press did nothing"
    );
}

fn on_screen(setup: &Setup) -> Shown {
    setup
        .ui
        .shown()
        .last()
        .cloned()
        .expect("something on screen")
}

#[test]
fn cancel_dismisses_the_keygen_check() {
    let mut setup = setup(2, None);
    let devices = everyone(&setup.net);
    assert_eq!(setup.net.keygen(devices, 2), None);
    assert!(matches!(on_screen(&setup), Shown::KeygenCheck(_)));

    cancel_then_press(&mut setup, Answer::Confirm);
    assert!(!sent_keygen_ack(&setup.net));
}

#[test]
fn cancel_dismisses_signing() {
    let (mut setup, wallet) = wallet(None);
    let signers = signers(&setup.net);
    setup.net.sign(wallet, test_message("pay Eve"), &signers);
    assert!(matches!(on_screen(&setup), Shown::Sign(_)));

    cancel_then_press(&mut setup, Answer::Confirm);
    assert!(!sent_signature_share(&setup.net));
}

#[test]
fn cancel_dismisses_address_verification() {
    let (mut setup, wallet) = wallet(None);
    let request = setup
        .net
        .app
        .verify_address(wallet.key_id, NormalIndex::ZERO);
    setup.net.send(request.unwrap());
    assert!(matches!(on_screen(&setup), Shown::VerifyAddress(_)));

    cancel_then_press(&mut setup, Answer::Confirm);
}

#[test]
fn cancel_dismisses_every_backup_prompt() {
    let (mut setup, wallet) = wallet(None);
    let our_id = setup.net.our_id;
    let display = setup
        .net
        .app
        .request_device_display_backup(our_id, wallet, APP_KEY);
    setup.net.send(display.unwrap());
    assert_eq!(on_screen(&setup), Shown::RevealBackup("Savings".into()));
    cancel_then_press(&mut setup, Answer::Confirm);
    assert!(!setup
        .ui
        .shown()
        .iter()
        .any(|s| matches!(s, Shown::ShowBackup(_))));

    setup.ui.then(Answer::Confirm);
    let display = setup
        .net
        .app
        .request_device_display_backup(our_id, wallet, APP_KEY);
    setup.net.send(display.unwrap());
    let Shown::ShowBackup(backup) = on_screen(&setup) else {
        panic!("backup not shown");
    };
    cancel_then_press(&mut setup, Answer::Confirm);
    assert!(!sent_misc(&setup.net, |m| matches!(
        m,
        CommsMisc::BackupRecorded
    )));

    let check = setup
        .net
        .app
        .request_device_check_backup(our_id, wallet, APP_KEY);
    setup.net.send(check.unwrap());
    assert_eq!(on_screen(&setup), Shown::CheckBackup("Savings".into()));
    cancel_then_press(&mut setup, Answer::Words(backup.clone()));
    assert!(!sent_misc(&setup.net, |m| matches!(
        m,
        CommsMisc::BackupChecked { .. }
    )));

    let enter = EnterPhysicalId::new(&mut setup.net.rng);
    let request = setup
        .net
        .app
        .tell_device_to_load_physical_backup(enter, our_id);
    setup.net.send(request);
    assert_eq!(on_screen(&setup), Shown::EnterBackup);
    cancel_then_press(&mut setup, Answer::Words(backup));
    assert!(!sent_physical_entered(&setup.net));
}

#[test]
fn cancel_dismisses_the_erase_prompt() {
    let mut setup = setup(0, None);
    setup.net.tell_ours(CoordinatorSendBody::DataErase);
    assert_eq!(on_screen(&setup), Shown::ConfirmErase);

    cancel_then_press(&mut setup, Answer::Confirm);
    assert!(!setup.net.erase_confirmed);
    assert!(setup.path.exists());
}

#[test]
fn cancel_drops_the_pending_name() {
    let mut setup = setup(2, Some(Answer::Confirm));
    setup.net.tell_ours(CoordinatorSendBody::Cancel);
    let devices = everyone(&setup.net);
    setup.net.keygen(devices, 2).expect("keygen finished");

    let named = setup.net.ours_sent.iter().any(|body| {
        matches!(
            body,
            frostsnap_coordinator::frostsnap_comms::DeviceSendBody::SetName { .. }
        )
    });
    assert!(!named, "the name was cancelled, so there's none to save");
}

/// A name preview replaces the screen, as on Frostsnap devices: the prompt it covered is gone.
#[test]
fn a_name_preview_takes_the_prompt_down() {
    let (mut setup, wallet) = wallet(None);
    let signers = signers(&setup.net);
    setup.net.sign(wallet, test_message("pay Eve"), &signers);
    setup.net.tell_ours(preview("Eve's"));
    assert_eq!(on_screen(&setup), Shown::NamePreview("Eve's".into()));

    setup.ui.press(Answer::Confirm);
    setup.net.run();
    assert!(!sent_signature_share(&setup.net));
}
