//! Entering a backup: completing words from the word list, and decoding the whole backup.

use signer_core::ui::BackupWords;
use signer_laptop::words::{BackupEntry, WordState};

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";

fn typed(backup: &str) -> BackupEntry {
    let mut parts = backup.split_whitespace();
    let share_number = parts.next().unwrap().trim_start_matches('#').into();
    let mut entry = BackupEntry {
        share_number,
        ..BackupEntry::default()
    };
    for (word, typed) in entry.words.iter_mut().zip(parts) {
        *word = typed.to_lowercase();
    }
    entry
}

#[test]
fn completes_a_word_from_its_first_letters() {
    let mut entry = BackupEntry::default();
    entry.words[0] = "mis".into();
    assert_eq!(entry.state(0), WordState::Typing);
    assert_eq!(entry.suggestions(0), ["MISERY", "MISS", "MISTAKE"]);

    entry.pick(0, "MISS");
    assert_eq!(entry.state(0), WordState::Known);
    assert_eq!(entry.words[0], "MISS");
}

#[test]
fn suggestions_stop_at_a_handful() {
    let mut entry = BackupEntry::default();
    entry.words[3] = "a".into();
    assert_eq!(
        entry.suggestions(3).len(),
        signer_laptop::words::MAX_SUGGESTIONS
    );
    assert!(
        entry.suggestions(4).is_empty(),
        "nothing typed, nothing offered"
    );
}

#[test]
fn a_word_not_in_the_list_is_marked() {
    let mut entry = BackupEntry::default();
    assert_eq!(entry.state(0), WordState::Empty);
    entry.words[0] = "xylophone".into();
    assert_eq!(entry.state(0), WordState::Unknown);
    assert!(entry.suggestions(0).is_empty());
}

#[test]
fn case_and_spaces_dont_matter() {
    let mut entry = BackupEntry::default();
    entry.words[0] = "  Miss ".into();
    assert_eq!(entry.state(0), WordState::Known);
}

#[test]
fn a_whole_backup_decodes() {
    let entry = typed(BACKUP);
    assert!(entry.is_complete());
    let expected: BackupWords = BACKUP.parse().unwrap();
    assert_eq!(entry.backup(), Ok(expected));
}

#[test]
fn incomplete_until_every_word_and_the_share_number_are_in() {
    let mut entry = typed(BACKUP);
    entry.words[24].clear();
    assert!(!entry.is_complete());

    let mut entry = typed(BACKUP);
    entry.share_number = "one".into();
    assert!(!entry.is_complete());
}

#[test]
fn a_backup_that_doesnt_add_up_is_explained() {
    let mut entry = typed(BACKUP);
    entry.share_number = "2".into();
    assert_eq!(
        entry.backup(),
        Err("These words and share number don't make a backup. Check the share number and each word.".into())
    );
}

#[test]
fn clearing_forgets_every_word() {
    let mut entry = typed(BACKUP);
    entry.clear();
    assert!(entry.share_number.is_empty());
    assert!(entry.words.iter().all(String::is_empty));
}
