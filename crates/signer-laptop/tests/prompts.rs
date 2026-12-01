//! The screen the session puts up, and the answers the window hands back: an answer counts only
//! for the screen it was given on, once.

use signer_core::ui::{Answer, KeygenSummary, SignSummary, SignerUi};
use signer_laptop::prompts::{LaptopUi, Prompts, Screen};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";

fn laptop() -> (Prompts, LaptopUi) {
    let prompts = Prompts::new(|| {});
    (prompts.clone(), LaptopUi::new(prompts))
}

fn message(text: &str) -> SignSummary {
    SignSummary::Test {
        message: text.into(),
    }
}

#[test]
fn starts_at_home_and_each_prompt_is_a_new_screen() {
    let (prompts, mut ui) = laptop();
    assert_eq!(prompts.shown().screen, Screen::Home);
    let check = KeygenSummary {
        key_name: "Savings".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    };

    ui.keygen_check(&check);
    let first = prompts.shown();
    assert_eq!(first.screen, Screen::KeygenCheck(check));
    ui.sign(&message("hi"));
    let second = prompts.shown();
    assert_eq!(second.screen, Screen::Sign(message("hi")));
    assert_ne!(first.number, second.number);
}

#[test]
fn an_answer_reaches_the_session_once() {
    let (prompts, mut ui) = laptop();
    ui.sign(&message("hi"));
    let number = prompts.shown().number;
    assert_eq!(ui.poll(), None, "nothing before the user answers");

    assert!(prompts.answer(number, Answer::Confirm));
    assert!(prompts.shown().answered);
    assert!(
        !prompts.answer(number, Answer::Cancel),
        "one answer per screen"
    );
    assert_eq!(ui.poll(), Some(Answer::Confirm));
    assert_eq!(ui.poll(), None);
}

#[test]
fn an_answer_to_a_screen_that_was_replaced_is_dropped() {
    let (prompts, mut ui) = laptop();
    ui.sign(&message("small"));
    let seen = prompts.shown().number;
    ui.sign(&message("large"));

    assert!(!prompts.answer(seen, Answer::Confirm));
    assert_eq!(ui.poll(), None);
}

#[test]
fn an_answer_the_session_hasnt_taken_yet_goes_with_its_screen() {
    let (prompts, mut ui) = laptop();
    ui.sign(&message("small"));
    assert!(prompts.answer(prompts.shown().number, Answer::Confirm));
    ui.sign(&message("large"));
    assert_eq!(ui.poll(), None);
}

#[test]
fn a_screen_takes_only_its_own_kind_of_answer() {
    let (prompts, mut ui) = laptop();
    let words: signer_core::ui::BackupWords = BACKUP.parse().unwrap();
    assert!(
        !prompts.answer(prompts.shown().number, Answer::Confirm),
        "home asks nothing"
    );

    ui.enter_backup();
    let number = prompts.shown().number;
    assert!(!prompts.answer(number, Answer::Confirm), "words, not a yes");
    assert!(prompts.answer(number, Answer::Words(words.clone())));

    ui.sign(&message("hi"));
    assert!(!prompts.answer(prompts.shown().number, Answer::Words(words)));
}

#[test]
fn the_user_closes_a_screen_that_only_tells_them_something() {
    let (prompts, mut ui) = laptop();
    ui.backup_checked(true);
    let number = prompts.shown().number;
    prompts.close(number);
    assert_eq!(prompts.shown().screen, Screen::Home);

    ui.sign(&message("hi"));
    prompts.close(prompts.shown().number);
    assert_eq!(
        prompts.shown().screen,
        Screen::Sign(message("hi")),
        "a question needs an answer"
    );
}

#[test]
fn every_change_wakes_the_window() {
    let woken = Arc::new(AtomicUsize::new(0));
    let counter = woken.clone();
    let prompts = Prompts::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let mut ui = LaptopUi::new(prompts.clone());

    ui.confirm_erase();
    ui.dismiss();
    ui.dismiss();
    assert_eq!(woken.load(Ordering::SeqCst), 2, "home once is enough");
    assert_eq!(prompts.shown().screen, Screen::Home);
}
