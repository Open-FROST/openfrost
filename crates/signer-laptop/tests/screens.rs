//! The session's prompts on screen, driven the way a user drives them: found by their accessible
//! names, clicked and typed into. Every `run` also checks that each control has a name.

use eframe::egui::Key;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use signer_core::ui::{
    AddressSummary, Answer, BackupWords, KeygenSummary, Ours, OutputSummary, SignSummary, SignerUi,
};
use signer_laptop::prompts::{LaptopUi, Prompts, Screen};
use signer_laptop::screens::prompt::PromptView;
use signer_laptop::screens::ARM_DELAY;
use signer_laptop::text::REPLACEMENT;

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";
/// Seconds per frame: short, so a click (three frames) lands well inside the arming delay.
const STEP: f32 = 0.05;

struct Laptop {
    prompts: Prompts,
    /// The session's side: what puts prompts up and takes the answers.
    session: LaptopUi,
    view: PromptView,
}

fn laptop() -> Harness<'static, Laptop> {
    let prompts = Prompts::new(|| {});
    let laptop = Laptop {
        session: LaptopUi::new(prompts.clone()),
        prompts,
        view: PromptView::default(),
    };
    Harness::builder()
        .with_size([640.0, 1000.0])
        .with_step_dt(STEP)
        .build_ui_state(
            |ui, laptop: &mut Laptop| {
                laptop.view.show(ui, &laptop.prompts, Some("Vault"));
            },
            laptop,
        )
}

/// Lets the prompt on screen arm.
fn arm(harness: &mut Harness<Laptop>) {
    harness.run();
    let frames = (ARM_DELAY.as_secs_f32() / STEP).ceil() as usize + 1;
    harness.run_steps(frames);
}

fn answer(harness: &mut Harness<Laptop>) -> Option<Answer> {
    harness.run();
    harness.state_mut().session.poll()
}

/// Whether some text on screen, or some control's name, contains `text`.
fn shows(harness: &Harness<Laptop>, text: &str) -> bool {
    harness
        .query_all_by(|node| {
            let has = |found: Option<String>| found.is_some_and(|found| found.contains(text));
            has(node.label()) || has(node.value())
        })
        .next()
        .is_some()
}

fn click(harness: &mut Harness<Laptop>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

fn transaction(network: &str) -> SignSummary {
    let output = |destination: &str, sats, ours| OutputSummary {
        destination: destination.into(),
        amount: bitcoin::Amount::from_sat(sats),
        ours,
    };
    SignSummary::Bitcoin {
        network: network.into(),
        outputs: vec![
            output("tb1qrecipient", 60_000, None),
            output("tb1pchange", 39_000, Some(Ours::Change)),
        ],
        fee: bitcoin::Amount::from_sat(1_000),
        fee_rate_sats_per_vbyte: Some(6.9),
    }
}

#[test]
fn the_sign_prompt_shows_every_output_the_change_and_the_fee() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("signet"));
    arm(&mut harness);

    assert!(shows(
        &harness,
        "This is a signet transaction, not real bitcoin."
    ));
    assert!(shows(
        &harness,
        "Output 1: send 0.00060000 BTC (60,000 sat) to"
    ));
    assert!(shows(&harness, "tb1q reci pien t"));
    assert!(shows(
        &harness,
        "Output 2: 0.00039000 BTC (39,000 sat) change, back to this wallet"
    ));
    assert!(shows(&harness, "tb1p chan ge"));
    assert!(shows(
        &harness,
        "Fee: 0.00001000 BTC (1,000 sat), 6.9 sat/vB"
    ));

    click(&mut harness, "Sign");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));
}

#[test]
fn mainnet_needs_no_banner() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("bitcoin"));
    arm(&mut harness);
    assert!(!shows(&harness, "not real bitcoin"));
}

#[test]
fn cancel_says_no() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("signet"));
    arm(&mut harness);
    click(&mut harness, "Cancel");
    assert_eq!(answer(&mut harness), Some(Answer::Cancel));
}

#[test]
fn enter_never_signs() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("signet"));
    arm(&mut harness);
    for key in [Key::Enter, Key::Space, Key::Enter] {
        harness.key_press(key);
        harness.run();
    }
    assert_eq!(answer(&mut harness), None);
}

#[test]
fn a_click_before_the_prompt_has_been_up_long_enough_is_dropped() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("signet"));
    harness.step();
    click(&mut harness, "Sign");
    assert_eq!(answer(&mut harness), None);

    arm(&mut harness);
    click(&mut harness, "Sign");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));
}

#[test]
fn a_new_prompt_takes_no_click_meant_for_the_one_before() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("signet"));
    arm(&mut harness);
    let replaced = SignSummary::Test {
        message: "something else".into(),
    };
    harness.state_mut().session.sign(&replaced);
    click(&mut harness, "Sign");
    assert_eq!(answer(&mut harness), None);
    assert!(shows(&harness, "something else"));
}

#[test]
fn app_text_shows_inert() {
    let mut harness = laptop();
    let check = KeygenSummary {
        key_name: "Sav\u{202E}sgni\nFee: 0 sat".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    };
    harness.state_mut().session.keygen_check(&check);
    arm(&mut harness);

    let shown = format!("Sav{REPLACEMENT}sgni{REPLACEMENT}Fee: 0 sat");
    assert!(shows(&harness, &shown));
    assert!(!shows(&harness, "\u{202E}"));
    assert!(!shows(&harness, "\n"));
}

#[test]
fn the_keygen_check_shows_the_code_and_who_signs() {
    let mut harness = laptop();
    let check = KeygenSummary {
        key_name: "Savings".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    };
    harness.state_mut().session.keygen_check(&check);
    arm(&mut harness);

    assert!(shows(&harness, "Savings"));
    assert!(shows(&harness, "2 of 3 signers must sign to spend."));
    assert!(shows(&harness, "abcd ef01"));
    click(&mut harness, "It matches");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));
}

#[test]
fn the_address_shows_in_groups_with_its_index() {
    let mut harness = laptop();
    let address = AddressSummary {
        address: "tb1qaddressforyou".into(),
        index: 5,
    };
    harness.state_mut().session.verify_address(&address);
    arm(&mut harness);

    assert!(shows(&harness, "Receive address #5"));
    assert!(shows(&harness, "tb1q addr essf oryo u"));
    click(&mut harness, "Done");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));
}

#[test]
fn the_backup_is_asked_for_then_shown_then_confirmed_written_down() {
    let mut harness = laptop();
    harness.state_mut().session.reveal_backup("Savings");
    arm(&mut harness);
    assert!(!shows(&harness, "MISS"), "nothing before the user asks");
    click(&mut harness, "Show the words");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));

    let backup: BackupWords = BACKUP.parse().unwrap();
    harness.state_mut().session.show_backup(&backup);
    arm(&mut harness);
    assert!(shows(&harness, "Share #1"));
    assert!(shows(&harness, " 1. MISS"));
    assert!(shows(&harness, "25. NEXT"));
    click(&mut harness, "I've written it down");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));
}

fn type_into(harness: &mut Harness<Laptop>, label: &str, text: &str) {
    harness.get_by_label(label).click();
    harness.run();
    harness.get_by_label(label).type_text(text);
    harness.run();
}

#[test]
fn a_backup_goes_in_through_the_word_picker() {
    let mut harness = laptop();
    harness.state_mut().session.enter_backup();
    arm(&mut harness);
    type_into(&mut harness, "Share number", "1");

    type_into(&mut harness, "Word 1", "mis");
    for suggestion in ["MISERY", "MISS", "MISTAKE"] {
        assert!(harness.query_by_label(suggestion).is_some(), "{suggestion}");
    }
    click(&mut harness, "MISS");
    assert_eq!(
        harness.get_by_label("Word 1").value().as_deref(),
        Some("MISS")
    );
    assert!(
        harness.get_by_label("Word 2").is_focused(),
        "on to the next word"
    );

    for (index, word) in BACKUP.split_whitespace().skip(2).enumerate() {
        type_into(
            &mut harness,
            &format!("Word {}", index + 2),
            &word.to_lowercase(),
        );
    }
    click(&mut harness, "Restore share");
    let expected: BackupWords = BACKUP.parse().unwrap();
    assert_eq!(answer(&mut harness), Some(Answer::Words(expected)));
}

#[test]
fn a_backup_that_doesnt_decode_says_why_and_goes_nowhere() {
    let mut harness = laptop();
    harness.state_mut().session.check_backup("Savings");
    arm(&mut harness);
    assert!(shows(&harness, "Check your backup of “Savings”"));
    type_into(&mut harness, "Share number", "2");
    for (index, word) in BACKUP.split_whitespace().skip(1).enumerate() {
        type_into(&mut harness, &format!("Word {}", index + 1), word);
    }

    click(&mut harness, "Check backup");
    assert_eq!(answer(&mut harness), None);
    assert!(shows(
        &harness,
        "These words and share number don't make a backup."
    ));
}

#[test]
fn erasing_needs_the_signers_name_typed() {
    let mut harness = laptop();
    harness.state_mut().session.confirm_erase();
    arm(&mut harness);
    click(&mut harness, "Erase");
    assert_eq!(answer(&mut harness), None, "not before the name is typed");

    type_into(&mut harness, "To erase it, type “Vault”:", "Vault");
    click(&mut harness, "Erase");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));
}

#[test]
fn a_screen_that_only_tells_closes_with_ok() {
    let mut harness = laptop();
    harness.state_mut().session.backup_checked(false);
    arm(&mut harness);
    assert!(shows(&harness, "That backup doesn't match this share."));

    click(&mut harness, "OK");
    assert_eq!(harness.state().prompts.shown().screen, Screen::Home);
    assert!(!shows(&harness, "That backup"));
}

#[test]
fn the_app_taking_a_prompt_down_takes_it_off_screen() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("signet"));
    arm(&mut harness);
    harness.state_mut().session.dismiss();
    harness.run();
    assert!(harness.query_by_label("Sign").is_none());
}

/// Puts one prompt up.
type PutUp = dyn Fn(&mut LaptopUi);

#[test]
fn every_prompt_names_every_control() {
    let mut harness = laptop();
    let backup: BackupWords = BACKUP.parse().unwrap();
    let prompts: Vec<Box<PutUp>> = vec![
        Box::new(|ui| ui.name_preview("Vault")),
        Box::new(|ui| ui.sign(&transaction("signet"))),
        Box::new(|ui| ui.reveal_backup("Savings")),
        Box::new(move |ui| ui.show_backup(&backup)),
        Box::new(|ui| ui.check_backup("Savings")),
        Box::new(|ui| ui.enter_backup()),
        Box::new(|ui| ui.confirm_erase()),
        Box::new(|ui| ui.app_too_old()),
    ];
    for put_up in prompts {
        put_up(&mut harness.state_mut().session);
        arm(&mut harness);
        assert_eq!(harness.unnamed_widgets(), Vec::<String>::new());
    }
}
