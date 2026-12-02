//! The session's prompts on screen, driven the way a user drives them: found by their
//! accessible names, clicked, and filled with typed text. Every `run` also checks that each control
//! has a name.

mod common;

use common::*;
use eframe::egui::{self, Key};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use signer_core::ui::{AddressSummary, Answer, BackupWords, KeygenSummary, SignSummary, SignerUi};
use signer_laptop::prompts::{LaptopUi, Screen};
use signer_laptop::text::REPLACEMENT;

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
        "Output 1 sends 0.00060000 BTC (60,000 sat) to this address."
    ));
    assert!(shows(&harness, "tb1q reci pien t"));
    assert!(shows(
        &harness,
        "Output 2 sends 0.00039000 BTC (39,000 sat) back to this wallet, as change."
    ));
    assert!(shows(&harness, "tb1p chan ge"));
    assert!(shows(
        &harness,
        "The fee is 0.00001000 BTC (1,000 sat), at 6.9 sat/vB."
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

/// A button the user moved to with Tab takes Enter, as every button must for keyboard users. A
/// new prompt never inherits that focus.
#[test]
fn focus_on_a_button_never_carries_to_the_next_prompt() {
    let mut harness = laptop();
    harness.state_mut().session.sign(&transaction("signet"));
    arm(&mut harness);
    harness.get_by_label("Sign").focus();
    harness.run();
    assert!(harness.get_by_label("Sign").is_focused());

    let next = SignSummary::Test {
        message: "something else".into(),
    };
    harness.state_mut().session.sign(&next);
    arm(&mut harness);
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(answer(&mut harness), None);
    assert!(!harness.get_by_label("Sign").is_focused());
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

/// Combining marks stacked on one character draw far above and below their line. The app could
/// use them to smear over the signer's own text above that line.
#[test]
fn app_text_draws_nothing_over_the_lines_around_it() {
    let mut harness = laptop();
    let event_id = "0123456789abcdef".repeat(4);
    let smear = format!("x{}", "\u{300}".repeat(60)).repeat(40);
    let event = SignSummary::Nostr {
        event_id: event_id.clone(),
        content: smear,
    };
    harness.state_mut().session.sign(&event);
    arm(&mut harness);

    let id = harness.get_all_by_value(&event_id).next().unwrap().rect();
    let content = harness
        .query_all_by(|node| node.value().is_some_and(|text| text.starts_with('x')))
        .next()
        .unwrap()
        .rect();
    let inked = painted_text_bounds(&harness, content);
    assert!(!inked.intersects(id), "{inked:?} draws over {id:?}");
}

/// Where the text shapes inside `area` put ink.
fn painted_text_bounds(harness: &Harness<Laptop>, area: egui::Rect) -> egui::Rect {
    let mut inked = egui::Rect::NOTHING;
    for clipped in &harness.output().shapes {
        if let egui::Shape::Text(text) = &clipped.shape {
            let bounds = text.galley.mesh_bounds.translate(text.pos.to_vec2());
            if area.contains(text.pos) {
                inked = inked.union(bounds);
            }
        }
    }
    inked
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
fn erasing_needs_the_signers_name_typed() {
    let mut harness = laptop();
    harness.state_mut().session.confirm_erase();
    arm(&mut harness);
    click(&mut harness, "Erase");
    assert_eq!(answer(&mut harness), None, "not before the name is typed");

    type_into(&mut harness, "Type “Vault” to erase this signer.", "Vault");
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

/// Puts one prompt on screen.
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
