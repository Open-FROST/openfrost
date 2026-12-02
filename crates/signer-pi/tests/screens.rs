//! Every screen, drawn on the host and compared with a PNG in `tests/screens/`. Look at the PNGs
//! to see what the Pi shows. After changing a screen on purpose, run
//! `UPDATE_SCREENS=1 cargo test -p signer-pi --test screens` and look at the diff.

mod common;

use bitcoin::Amount;
use common::{board, ms, Board};
use embedded_graphics::pixelcolor::{Rgb565, Rgb888};
use embedded_graphics::prelude::*;
use signer_core::ui::{
    AddressSummary, KeygenSummary, Ours, OutputSummary, RestoredSummary, SignSummary, SignerUi,
};
use signer_pi::entry::password::PasswordEntry;
use signer_pi::entry::words::{BackupEntry, Choice};
use signer_pi::input::Button;
use signer_pi::screen::frame::{Frame, HEIGHT, WIDTH};
use signer_pi::screen::pickers;
use std::path::PathBuf;

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";

fn rgb(frame: &Frame) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((WIDTH * HEIGHT * 3) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let color = Rgb888::from(frame.pixel(x, y));
            bytes.extend([color.r(), color.g(), color.b()]);
        }
    }
    bytes
}

fn write_png(path: &PathBuf, pixels: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(pixels)
        .unwrap();
}

fn read_png(path: &PathBuf) -> Option<Vec<u8>> {
    let decoder = png::Decoder::new(std::fs::File::open(path).ok()?);
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut pixels).unwrap();
    Some(pixels)
}

/// Draws what the board shows now, and compares it with `tests/screens/<name>.png`.
fn snapshot(b: &mut Board, name: &str) {
    b.run(ms(50));
    compare(&b.screen.frame(), name);
}

fn compare(frame: &Frame, name: &str) {
    let pixels = rgb(frame);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/screens/{name}.png"));
    if std::env::var_os("UPDATE_SCREENS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(&path, &pixels);
        return;
    }
    let expected =
        read_png(&path).unwrap_or_else(|| panic!("no {name}.png: run with UPDATE_SCREENS=1"));
    assert!(
        expected == pixels,
        "{name} changed: run with UPDATE_SCREENS=1 and look at the diff"
    );
}

fn transaction() -> SignSummary {
    SignSummary::Bitcoin {
        network: "signet".into(),
        outputs: vec![
            OutputSummary {
                destination: "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c"
                    .into(),
                amount: Amount::from_sat(1_234_567),
                ours: None,
            },
            OutputSummary {
                destination: "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx".into(),
                amount: Amount::from_sat(50_000),
                ours: Some(Ours::Change),
            },
        ],
        fee: Amount::from_sat(1_234),
        fee_rate_sats_per_vbyte: Some(2.5),
    }
}

#[test]
fn idle() {
    let mut b = board();
    snapshot(&mut b, "idle");
}

#[test]
fn keygen() {
    let mut b = board();
    b.ui.keygen_check(&KeygenSummary {
        key_name: "Family savings".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    });
    snapshot(&mut b, "keygen");
}

#[test]
fn transaction_top_and_end_while_held() {
    let mut b = board();
    b.ui.sign(&transaction());
    snapshot(&mut b, "sign-transaction");
    b.hand.taps(&[Button::Down; 12]);
    b.run_hand();
    b.hand.hold(Button::A, ms(0), ms(1500));
    b.run(ms(1000));
    snapshot(&mut b, "sign-transaction-end-holding");
}

#[test]
fn app_text_is_inert_on_screen() {
    let mut b = board();
    b.ui.sign(&SignSummary::Test {
        message: "Pay Bob\n\u{202E}evil\u{200B} 🙂".into(),
    });
    snapshot(&mut b, "sign-test-message-inert");
}

#[test]
fn nostr() {
    let mut b = board();
    b.ui.sign(&SignSummary::Nostr {
        event_id: "5c83da77af1dec6d7289834998ad7aafbd9e2191396d75ec3cc27f5a77226f36".into(),
        content: "gm nostr".into(),
    });
    snapshot(&mut b, "sign-nostr");
}

#[test]
fn verify_address() {
    let mut b = board();
    b.ui.verify_address(&AddressSummary {
        address: "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c".into(),
        index: 7,
    });
    snapshot(&mut b, "verify-address");
}

#[test]
fn backup_shown() {
    let mut b = board();
    b.ui.show_backup(&BACKUP.parse().unwrap());
    snapshot(&mut b, "show-backup");
}

#[test]
fn backup_entry() {
    let mut b = board();
    b.ui.check_backup("Family savings");
    snapshot(&mut b, "backup-share-number");
    b.hand
        .taps(&[Button::Press, Button::Right, Button::Right, Button::Press]);
    b.run_hand();
    snapshot(&mut b, "backup-letters");
    b.hand.taps(&[Button::Right, Button::Press, Button::Press]);
    b.run_hand();
    snapshot(&mut b, "backup-words");
}

#[test]
fn restored() {
    let mut b = board();
    b.ui.backup_saved(&RestoredSummary {
        key_name: Some("Family savings".into()),
        share_index: "2".into(),
        threshold: Some(2),
    });
    snapshot(&mut b, "backup-saved");
}

#[test]
fn erase() {
    let mut b = board();
    b.ui.confirm_erase();
    snapshot(&mut b, "erase");
}

#[test]
fn app_too_old() {
    let mut b = board();
    b.ui.app_too_old();
    snapshot(&mut b, "app-too-old");
}

/// The screens are drawn in the bonnet's colours: a sanity check on the snapshot harness.
#[test]
fn a_snapshot_is_not_blank() {
    let mut b = board();
    b.run(ms(50));
    let frame = b.screen.frame();
    let colours: std::collections::HashSet<_> = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
        .map(|(x, y)| frame.pixel(x, y))
        .collect();
    assert!(colours.len() > 3);
    assert!(colours.contains(&Rgb565::BLACK));
}

#[test]
fn password() {
    let mut entry = PasswordEntry::default();
    for button in [
        Button::Press,
        Button::Right,
        Button::Press,
        Button::Down,
        Button::Down,
    ] {
        entry.on(button);
    }
    let mut frame = Frame::default();
    pickers::password(&mut frame, "Device password", &entry);
    compare(&frame, "password");
}

#[test]
fn review_of_a_wrong_backup() {
    let backup: frost_backup::ShareBackup = BACKUP.parse().unwrap();
    let mut entry = BackupEntry::new();
    entry.on(Button::Press);
    for word in backup.to_words().iter().rev() {
        while entry.choices().first() != Some(&Choice::Word(word)) {
            let next = word[entry.prefix().len()..].chars().next().unwrap();
            let at = entry
                .choices()
                .iter()
                .position(|c| *c == Choice::Letter(next));
            match at {
                Some(at) => {
                    while entry.cursor() != at {
                        entry.on(Button::Right);
                    }
                    entry.on(Button::Press);
                }
                None => break,
            }
        }
        let at = entry
            .choices()
            .iter()
            .position(|c| *c == Choice::Word(word))
            .unwrap();
        while entry.cursor() != at {
            entry.on(Button::Right);
        }
        entry.on(Button::Press);
    }
    entry.on(Button::A);
    for _ in 0..4 {
        entry.on(Button::Down);
    }
    let mut frame = Frame::default();
    pickers::backup(&mut frame, "Restore a share", None, &entry);
    compare(&frame, "backup-review-not-valid");
}
