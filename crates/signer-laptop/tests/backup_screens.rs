//! The backup on screen: asked for, shown, and typed back in with the word picker.

mod common;

use common::*;
use eframe::egui::Key;
use egui_kittest::kittest::Queryable;
use signer_core::ui::{Answer, BackupWords, SignerUi};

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
    click(&mut harness, "I've written down the backup");
    assert_eq!(answer(&mut harness), Some(Answer::Confirm));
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

    type_words(&mut harness, BACKUP, 2);
    click(&mut harness, "Restore share");
    let expected: BackupWords = BACKUP.parse().unwrap();
    assert_eq!(answer(&mut harness), Some(Answer::Words(expected)));
}

/// Types `backup`'s words from word `from` on, in lower case like the user.
fn type_words(harness: &mut egui_kittest::Harness<Laptop>, backup: &str, from: usize) {
    for (index, word) in backup.split_whitespace().skip(from).enumerate() {
        let label = format!("Word {}", index + from);
        type_into(harness, &label, &word.to_lowercase());
    }
}

#[test]
fn enter_takes_the_only_completion_and_moves_on() {
    let mut harness = laptop();
    harness.state_mut().session.enter_backup();
    arm(&mut harness);

    type_into(&mut harness, "Word 1", "abando");
    harness.key_press(Key::Enter);
    harness.run();
    let first = harness.get_by_label("Word 1").value();
    assert_eq!(first.as_deref(), Some("ABANDON"));
    assert!(harness.get_by_label("Word 2").is_focused());
    assert_eq!(
        answer(&mut harness),
        None,
        "Enter enters a word, nothing more"
    );
}

#[test]
fn a_backup_that_doesnt_decode_says_why_and_goes_nowhere() {
    let mut harness = laptop();
    harness.state_mut().session.check_backup("Savings");
    arm(&mut harness);
    assert!(shows(&harness, "Check your backup of “Savings”"));
    type_into(&mut harness, "Share number", "2");
    type_words(&mut harness, BACKUP, 1);

    click(&mut harness, "Check backup");
    assert_eq!(answer(&mut harness), None);
    assert!(shows(
        &harness,
        "These words and share number don't make a backup."
    ));
}
