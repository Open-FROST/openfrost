//! The Pi's prompts, answered with the buttons: hold A to confirm, B to refuse, and nothing
//! the user didn't mean.

mod common;

use bitcoin::Amount;
use common::{board, ms};
use frost_backup::ShareBackup;
use signer_core::ui::{
    AddressSummary, Answer, KeygenSummary, OutputSummary, SignSummary, SignerUi,
};
use signer_pi::entry::words::{BackupEntry, Choice};
use signer_pi::input::{Button, Clock};
use signer_pi::ui::{CONFIRM_HOLD, ERASE_HOLD};

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";

fn keygen() -> KeygenSummary {
    KeygenSummary {
        key_name: "Family savings".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    }
}

/// A transaction too long for one screen.
fn long_transaction() -> SignSummary {
    let output = OutputSummary {
        destination: "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c".into(),
        amount: Amount::from_sat(10_000),
        ours: None,
    };
    SignSummary::Bitcoin {
        network: "signet".into(),
        outputs: vec![output.clone(), output],
        fee: Amount::from_sat(500),
        fee_rate_sats_per_vbyte: None,
    }
}

#[test]
fn holding_a_confirms_once() {
    let mut b = board();
    b.ui.keygen_check(&keygen());
    b.hand.hold(Button::A, ms(100), CONFIRM_HOLD + ms(500));
    assert_eq!(b.run_hand(), [Answer::Confirm]);
}

#[test]
fn a_short_press_of_a_does_nothing() {
    let mut b = board();
    b.ui.keygen_check(&keygen());
    b.hand.hold(Button::A, ms(100), CONFIRM_HOLD - ms(300));
    assert_eq!(b.run_hand(), []);
}

#[test]
fn b_refuses() {
    let mut b = board();
    b.ui.sign(&SignSummary::Test {
        message: "hi".into(),
    });
    b.hand.taps(&[Button::B]);
    assert_eq!(b.run_hand(), [Answer::Cancel]);
}

/// A button already down when a prompt appears was meant for the screen before: it counts only
/// once it has been let go and pressed again.
#[test]
fn a_button_held_from_before_does_not_answer() {
    let mut b = board();
    b.hand.hold(Button::A, ms(0), ms(5000));
    b.hand.hold(Button::B, ms(0), ms(500));
    b.run(ms(200));
    b.ui.keygen_check(&keygen());
    assert_eq!(b.run_hand(), []);

    b.hand.hold(Button::A, ms(100), CONFIRM_HOLD + ms(200));
    assert_eq!(b.run_hand(), [Answer::Confirm]);
}

/// Every output must have been on screen before the signature can be confirmed.
#[test]
fn a_long_prompt_is_read_to_the_end_before_it_confirms() {
    let mut b = board();
    b.ui.sign(&long_transaction());
    b.hand.hold(Button::A, ms(100), CONFIRM_HOLD + ms(500));
    assert_eq!(b.run_hand(), [], "confirmed unread");

    b.hand.taps(&[Button::Down; 20]);
    assert_eq!(b.run_hand(), []);
    b.hand.hold(Button::A, ms(0), CONFIRM_HOLD + ms(500));
    assert_eq!(b.run_hand(), [Answer::Confirm]);
}

#[test]
fn erasing_takes_a_long_hold() {
    let mut b = board();
    b.ui.confirm_erase();
    b.hand.hold(Button::A, ms(100), CONFIRM_HOLD + ms(500));
    assert_eq!(b.run_hand(), []);
    b.hand.hold(Button::A, ms(100), ERASE_HOLD + ms(200));
    assert_eq!(b.run_hand(), [Answer::Confirm]);
}

#[test]
fn an_address_closes_with_either_button() {
    for button in [Button::A, Button::B] {
        let mut b = board();
        b.ui.verify_address(&AddressSummary {
            address: "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx".into(),
            index: 3,
        });
        b.hand.taps(&[button]);
        assert_eq!(b.run_hand(), [Answer::Confirm]);
    }
}

#[test]
fn notices_take_no_answer() {
    let mut b = board();
    b.ui.backup_checked(true);
    b.hand.hold(Button::A, ms(100), ERASE_HOLD + ms(200));
    b.hand.taps(&[Button::B, Button::Press]);
    assert_eq!(b.run_hand(), []);
    b.ui.dismiss();
    b.hand.hold(Button::A, ms(100), ERASE_HOLD + ms(200));
    assert_eq!(b.run_hand(), []);
}

/// The joystick moves that type `backup`, worked out on an entry of our own.
fn moves_for(backup: &ShareBackup) -> Vec<Button> {
    let mut entry = BackupEntry::new();
    let mut moves = vec![Button::Press];
    entry.on(Button::Press);
    for word in backup.to_words() {
        let mut typed = 0;
        loop {
            let choice = match entry.choices().contains(&Choice::Word(word)) {
                true => Choice::Word(word),
                false => Choice::Letter(word[typed..].chars().next().unwrap()),
            };
            let at = entry.choices().iter().position(|c| *c == choice).unwrap();
            while entry.cursor() != at {
                entry.on(Button::Right);
                moves.push(Button::Right);
            }
            entry.on(Button::Press);
            moves.push(Button::Press);
            if choice == Choice::Word(word) {
                break;
            }
            typed += 1;
        }
    }
    moves.push(Button::A);
    moves
}

#[test]
fn a_backup_entered_with_the_joystick() {
    let backup: ShareBackup = BACKUP.parse().unwrap();
    let mut b = board();
    b.ui.enter_backup();
    b.hand.taps(&moves_for(&backup));
    assert_eq!(b.run_hand(), [Answer::Words(backup)]);
}

#[test]
fn backing_out_of_a_backup_cancels_it() {
    let mut b = board();
    b.ui.check_backup("Family savings");
    b.hand.taps(&[Button::B]);
    assert_eq!(b.run_hand(), [Answer::Cancel]);
}

/// The screen is redrawn when something changes, not on every poll.
#[test]
fn the_screen_is_drawn_only_when_it_changes() {
    let mut b = board();
    b.ui.keygen_check(&keygen());
    b.run(ms(1000));
    assert_eq!(b.screen.shown(), 1);
    b.hand.hold(Button::A, ms(0), ms(1000));
    b.run(ms(1000));
    let while_holding = b.screen.shown();
    assert!((5..60).contains(&while_holding), "{while_holding} frames");
}

/// A tap, then a stall in polling (a slow write, say): the time nobody watched isn't a hold.
#[test]
fn a_tap_before_a_stall_is_not_a_hold() {
    let mut b = board();
    b.ui.keygen_check(&keygen());
    b.run(ms(100));
    b.hand.hold(Button::A, ms(0), ms(60));
    b.run(ms(40));
    b.clock.sleep(CONFIRM_HOLD + ms(100));
    assert_eq!(b.run(ms(500)), []);
}

/// Let go and pressed again during a stall: the hold restarts.
#[test]
fn a_hold_counts_only_time_watched() {
    let mut b = board();
    b.ui.keygen_check(&keygen());
    b.run(ms(100));
    b.hand.hold(Button::A, ms(0), ms(500));
    b.hand.hold(Button::A, ms(1500), ms(1000));
    b.run(ms(400));
    b.clock.sleep(ms(1500));
    assert_eq!(b.run(ms(800)), [], "the second press is new: under 2 s");
}

/// A press that hasn't settled yet when a new prompt appears was meant for the previous prompt.
#[test]
fn a_press_still_settling_does_not_answer_a_new_prompt() {
    let mut b = board();
    b.ui.keygen_check(&keygen());
    b.run(ms(100));
    b.hand.hold(Button::A, ms(0), CONFIRM_HOLD + ms(1500));
    b.run(ms(10));
    b.ui.sign(&SignSummary::Test {
        message: "hi".into(),
    });
    assert_eq!(b.run_hand(), []);
    b.hand.hold(Button::A, ms(100), CONFIRM_HOLD + ms(200));
    assert_eq!(b.run_hand(), [Answer::Confirm]);
}

/// A contact that bounces open for a moment while A is held: the hold starts over from then,
/// and the user needn't let go and press again.
#[test]
fn a_bounce_during_a_hold_restarts_it_without_a_new_press() {
    let mut b = board();
    b.ui.keygen_check(&keygen());
    b.run(ms(100));
    b.hand.hold(Button::A, ms(0), ms(1000));
    b.hand.hold(Button::A, ms(1010), CONFIRM_HOLD + ms(1000));
    assert_eq!(b.run_hand(), [Answer::Confirm]);
}
