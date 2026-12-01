//! The terminal prompts: the development banner above every one, and the user's typed answers.

use signer_core::ui::{
    AddressSummary, Answer, KeygenSummary, Ours, OutputSummary, RestoredSummary, SignSummary,
    SignerUi,
};
use signer_desktop::terminal_ui::{Lines, TerminalUi, BANNER};
use std::io::Write;
use std::sync::{mpsc, Arc, Mutex};

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";

/// What the terminal printed.
#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Vec<u8>>>);

impl Write for Screen {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Screen {
    fn take(&self) -> String {
        String::from_utf8(std::mem::take(&mut *self.0.lock().unwrap())).unwrap()
    }
}

fn terminal() -> (TerminalUi<Screen>, mpsc::Sender<String>, Screen) {
    let (typing, lines) = Lines::channel();
    let screen = Screen::default();
    (TerminalUi::new(lines, screen.clone()), typing, screen)
}

fn transaction() -> SignSummary {
    SignSummary::Bitcoin {
        network: "signet".into(),
        outputs: vec![
            OutputSummary {
                destination: "tb1qrecipient".into(),
                amount: bitcoin::Amount::from_sat(60_000),
                ours: None,
            },
            OutputSummary {
                destination: "tb1pchange".into(),
                amount: bitcoin::Amount::from_sat(39_000),
                ours: Some(Ours::Change),
            },
        ],
        fee: bitcoin::Amount::from_sat(1_000),
        fee_rate_sats_per_vbyte: Some(6.9),
    }
}

/// Puts one prompt on screen.
type Show = dyn Fn(&mut TerminalUi<Screen>);

#[test]
fn every_prompt_shows_the_banner_and_what_it_asks() {
    let (mut ui, _typing, screen) = terminal();
    let backup: signer_core::ui::BackupWords = BACKUP.parse().unwrap();
    let check = KeygenSummary {
        key_name: "Savings".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    };
    let address = AddressSummary {
        address: "tb1qaddress".into(),
        index: 5,
    };
    let restored = RestoredSummary {
        key_name: Some("Savings".into()),
        share_index: "1".into(),
        threshold: Some(2),
    };
    let prompts: Vec<(Box<Show>, &[&str])> = vec![
        (Box::new(|ui| ui.name_preview("Pi")), &["Pi"]),
        (
            Box::new(move |ui| ui.keygen_check(&check)),
            &["Savings", "2 of its 3", "abcd ef01"],
        ),
        (
            Box::new(|ui| ui.sign(&transaction())),
            &[
                "signet",
                "tb1qrecipient",
                "60000",
                "change",
                "tb1pchange",
                "1000",
            ],
        ),
        (
            Box::new(move |ui| ui.verify_address(&address)),
            &["#5", "tb1qaddress"],
        ),
        (Box::new(|ui| ui.reveal_backup("Savings")), &["Savings"]),
        (
            Box::new(move |ui| ui.show_backup(&backup)),
            &["#1", "MISS", "NEXT"],
        ),
        (Box::new(|ui| ui.check_backup("Savings")), &["Savings"]),
        (Box::new(|ui| ui.enter_backup()), &["backup"]),
        (
            Box::new(move |ui| ui.backup_saved(&restored)),
            &["Savings", "1"],
        ),
        (Box::new(|ui| ui.confirm_erase()), &["Erase"]),
        (
            Box::new(|ui| ui.app_too_old()),
            &[signer_core::ui::APP_TOO_OLD],
        ),
    ];
    for (show, says) in prompts {
        show(&mut ui);
        let printed = screen.take();
        assert!(printed.contains(BANNER), "no banner over:\n{printed}");
        for text in says {
            assert!(printed.contains(text), "{text:?} missing from:\n{printed}");
        }
        assert!(!printed.contains("passphrase"));
    }
}

#[test]
fn typed_answers() {
    let (mut ui, typing, screen) = terminal();
    ui.confirm_erase();
    assert_eq!(ui.poll(), None);
    typing.send("maybe".into()).unwrap();
    assert_eq!(ui.poll(), None, "not an answer");
    typing.send("yes".into()).unwrap();
    assert_eq!(ui.poll(), Some(Answer::Confirm));
    typing.send("yes".into()).unwrap();
    assert_eq!(ui.poll(), None, "nothing on screen to answer");

    ui.enter_backup();
    typing.send("#1 NOT A BACKUP".into()).unwrap();
    assert_eq!(ui.poll(), None);
    assert!(screen.take().contains("aren't a backup"));
    typing.send(BACKUP.into()).unwrap();
    assert_eq!(ui.poll(), Some(Answer::Words(BACKUP.parse().unwrap())));

    ui.sign(&transaction());
    typing.send("no".into()).unwrap();
    assert_eq!(ui.poll(), Some(Answer::Cancel));
}

#[test]
fn typing_ahead_never_answers_the_next_prompt() {
    let (mut ui, typing, _screen) = terminal();
    typing.send("yes".into()).unwrap();
    ui.confirm_erase();
    assert_eq!(ui.poll(), None);
}

#[test]
fn dismiss_goes_back_to_ready_once() {
    let (mut ui, typing, screen) = terminal();
    ui.sign(&transaction());
    typing.send("yes".into()).unwrap();
    assert_eq!(ui.poll(), Some(Answer::Confirm));
    screen.take();

    ui.dismiss();
    assert!(
        screen.take().contains("The signer is ready."),
        "after an answer"
    );
    ui.dismiss();
    assert_eq!(screen.take(), "", "already there");
}

/// Text from the app can't steer the terminal or forge lines of the screen.
#[test]
fn app_text_is_shown_inert() {
    let (mut ui, _typing, screen) = terminal();
    let check = KeygenSummary {
        key_name: "Savings\n\n    0000 0000\x1b[8m\u{202e}".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    };
    ui.keygen_check(&check);
    ui.sign(&SignSummary::Test {
        message: "pay\x07\x1b[2J".into(),
    });

    let printed = screen.take();
    assert!(
        !printed.contains('\x1b') && !printed.contains('\x07') && !printed.contains('\u{202e}')
    );
    assert!(!printed.contains("\n    0000 0000"), "{printed}");
    assert!(printed.contains("abcd ef01"));
}

/// Half a line typed for one prompt can't finish as the answer to the next: a new screen
/// throws away what the terminal holds, typed but not yet entered.
#[test]
fn a_half_typed_answer_dies_with_its_prompt() {
    let pair = nix::pty::openpty(None, None).unwrap();
    let mut keyboard = std::fs::File::from(pair.master);
    let lines = Lines::terminal(std::fs::File::from(pair.slave)).unwrap();
    let screen = Screen::default();
    let mut ui = TerminalUi::new(lines, screen.clone());

    ui.sign(&transaction());
    keyboard.write_all(b"ye").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    ui.confirm_erase();
    screen.take();
    keyboard.write_all(b"s\n").unwrap();

    let started = std::time::Instant::now();
    while !screen.take().contains("Type yes or no.") {
        assert_eq!(ui.poll(), None, "the old half line confirmed the erase");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "line never came"
        );
    }
}
