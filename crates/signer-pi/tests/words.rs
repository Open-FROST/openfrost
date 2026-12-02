use frost_backup::bip39_words::BIP39_WORDS;
use frost_backup::{ShareBackup, NUM_WORDS};
use signer_pi::entry::words::{choices, BackupEntry, Choice, Outcome, Stage};
use signer_pi::input::Button;

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";

#[test]
fn every_word_takes_at_most_four_letters() {
    for word in BIP39_WORDS {
        let mut prefix = String::new();
        while !choices(&prefix).contains(&Choice::Word(word)) {
            let next = word[prefix.len()..].chars().next().unwrap();
            assert!(choices(&prefix).contains(&Choice::Letter(next)), "{word}");
            prefix.push(next);
        }
        assert!(prefix.len() <= 4, "{word} needs {prefix}");
    }
}

#[test]
fn choices_are_letters_until_few_words_are_left() {
    let first = choices("");
    assert_eq!(first.len(), 25, "every letter but X");
    assert!(!first.contains(&Choice::Letter('X')));
    assert_eq!(choices("ZOO"), [Choice::Word("ZOO")]);
    assert_eq!(choices("CARR"), [Choice::Word("CARRY")]);
}

/// "CAR" is a word, and seven words start with it: it is offered among the letters that extend
/// the prefix.
#[test]
fn a_whole_word_is_offered_among_letters() {
    let car = choices("CAR");
    assert_eq!(car[0], Choice::Word("CAR"));
    assert!(car.contains(&Choice::Letter('R')));
}

/// The letter grid's cells fit four characters, so a word offered among letters must also fit in a
/// cell.
#[test]
fn words_offered_among_letters_are_short() {
    for word in BIP39_WORDS {
        let offered = choices(word);
        if offered.iter().any(|c| matches!(c, Choice::Letter(_))) {
            assert!(word.len() <= 4, "{word}");
        }
    }
}

/// Moves to `choice` with the joystick and picks it with a press.
fn pick(entry: &mut BackupEntry, choice: Choice) -> Outcome {
    let at = entry.choices().iter().position(|c| *c == choice);
    let at = at.unwrap_or_else(|| panic!("{choice:?} isn't offered"));
    while entry.cursor() != at {
        assert_eq!(entry.on(Button::Right), Outcome::Continue);
    }
    entry.on(Button::Press)
}

fn type_word(entry: &mut BackupEntry, word: &'static str) -> Outcome {
    let mut typed = 0;
    loop {
        if entry.choices().contains(&Choice::Word(word)) {
            return pick(entry, Choice::Word(word));
        }
        let next = word[typed..].chars().next().unwrap();
        assert_eq!(pick(entry, Choice::Letter(next)), Outcome::Continue);
        typed += 1;
    }
}

fn type_backup(entry: &mut BackupEntry, backup: &ShareBackup) {
    assert_eq!(entry.stage(), Stage::Index);
    assert_eq!(
        entry.on(Button::Press),
        Outcome::Continue,
        "#1 is the start"
    );
    for word in backup.to_words() {
        assert_eq!(type_word(entry, word), Outcome::Continue);
    }
    assert_eq!(entry.stage(), Stage::Review);
}

#[test]
fn a_backup_typed_with_the_joystick() {
    let backup: ShareBackup = BACKUP.parse().unwrap();
    let mut entry = BackupEntry::new();
    type_backup(&mut entry, &backup);
    assert_eq!(entry.on(Button::A), Outcome::Done(backup));
}

#[test]
fn the_share_number_goes_up_and_down() {
    let mut entry = BackupEntry::new();
    assert_eq!(entry.index(), 1);
    entry.on(Button::Up);
    entry.on(Button::Up);
    entry.on(Button::Down);
    assert_eq!(entry.index(), 2);
    for _ in 0..5 {
        entry.on(Button::Down);
    }
    assert_eq!(entry.index(), 0);
}

#[test]
fn b_goes_back_a_letter_then_a_word_then_stops() {
    let mut entry = BackupEntry::new();
    entry.on(Button::Press);
    type_word(&mut entry, "MISS");
    assert_eq!(entry.stage(), Stage::Word(1));
    pick(&mut entry, Choice::Letter('D'));
    assert_eq!(entry.prefix(), "D");

    assert_eq!(entry.on(Button::B), Outcome::Continue);
    assert_eq!((entry.stage(), entry.prefix()), (Stage::Word(1), ""));
    assert_eq!(entry.on(Button::B), Outcome::Continue);
    assert_eq!((entry.stage(), entry.words()[0]), (Stage::Word(0), None));
    assert_eq!(entry.on(Button::B), Outcome::Continue);
    assert_eq!(entry.stage(), Stage::Index);
    assert_eq!(entry.on(Button::B), Outcome::Cancel);
}

#[test]
fn a_wrong_word_is_caught_and_fixed_in_review() {
    let backup: ShareBackup = BACKUP.parse().unwrap();
    let mut words = backup.to_words();
    words[6] = "ABANDON";
    let mut entry = BackupEntry::new();
    entry.on(Button::Press);
    for word in words {
        type_word(&mut entry, word);
    }

    assert_eq!(entry.on(Button::A), Outcome::Continue);
    assert!(entry.invalid());
    // Line 0 is the share number, so word 7 is line 7.
    for _ in 0..7 {
        entry.on(Button::Down);
    }
    entry.on(Button::Press);
    assert_eq!(entry.stage(), Stage::Word(6));
    type_word(&mut entry, backup.to_words()[6]);
    assert_eq!(entry.stage(), Stage::Review);
    assert!(!entry.invalid());
    assert_eq!(entry.on(Button::A), Outcome::Done(backup));
}

#[test]
fn review_lists_every_word() {
    let backup: ShareBackup = BACKUP.parse().unwrap();
    let mut entry = BackupEntry::new();
    type_backup(&mut entry, &backup);
    let entered: Vec<_> = entry.words().iter().map(|w| w.unwrap()).collect();
    assert_eq!(entered.len(), NUM_WORDS);
    assert_eq!(entered, backup.to_words());
}
