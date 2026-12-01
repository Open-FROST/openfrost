//! What each screen shows: the design's "What the signer shows", and app text kept inert.

use bitcoin::Amount;
use signer_core::ui::{
    AddressSummary, KeygenSummary, Ours, OutputSummary, RestoredSummary, SignSummary,
};
use signer_pi::screen::content;
use signer_pi::screen::page::{Tone, COLUMNS};

const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";
const P2TR: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";

fn keygen() -> KeygenSummary {
    KeygenSummary {
        key_name: "Family savings".into(),
        threshold: 2,
        signers: 3,
        check_code: "abcd ef01".into(),
    }
}

fn transaction() -> SignSummary {
    SignSummary::Bitcoin {
        network: "signet".into(),
        outputs: vec![
            OutputSummary {
                destination: P2TR.into(),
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

/// The text with line breaks and grouping spaces taken out, to look for a whole value in it.
fn joined(text: &str) -> String {
    text.split_whitespace().collect()
}

#[test]
fn keygen_shows_name_threshold_signers_and_check_code() {
    let text = content::keygen(&keygen()).text();
    for shown in ["Family savings", "2 of 3", "abcd ef01"] {
        assert!(text.contains(shown), "{shown} missing from\n{text}");
    }
}

#[test]
fn a_transaction_shows_every_output_change_fee_and_network() {
    let text = content::sign(&transaction()).text();
    for shown in [
        "signet",
        "0.01234567 BTC",
        "0.00050000 BTC",
        "0.00001234 BTC",
    ] {
        assert!(text.contains(shown), "{shown} missing from\n{text}");
    }
    assert!(text.contains("2.5 sat/vB"));
    assert!(
        joined(&text).contains(P2TR),
        "the address, grouped, in full"
    );
    let change = text.lines().find(|l| l.contains("Output 2")).unwrap();
    assert!(change.contains("change"), "{change}");
    let payment = text.lines().find(|l| l.contains("Output 1")).unwrap();
    assert!(!payment.contains("change"), "{payment}");
}

#[test]
fn an_address_to_verify_shows_its_index() {
    let address = AddressSummary {
        address: P2TR.into(),
        index: 7,
    };
    let text = content::verify_address(&address).text();
    assert!(text.contains("#7"));
    assert!(joined(&text).contains(P2TR));
}

#[test]
fn a_backup_shows_its_share_index_and_every_word() {
    let backup: frost_backup::ShareBackup = BACKUP.parse().unwrap();
    let text = content::show_backup(&backup).text();
    assert!(text.contains("#1"));
    for (i, word) in backup.to_words().iter().enumerate() {
        assert!(text.contains(&format!("{}. {word}", i + 1)), "{word}");
    }
}

#[test]
fn a_restore_shows_what_was_restored() {
    let restored = RestoredSummary {
        key_name: Some("Family savings".into()),
        share_index: "2".into(),
        threshold: Some(2),
    };
    let text = content::backup_saved(&restored).text();
    for shown in ["#2", "Family savings", "2 of"] {
        assert!(text.contains(shown), "{shown} missing from\n{text}");
    }
}

#[test]
fn app_text_is_inert_and_wrapped() {
    let sneaky = KeygenSummary {
        key_name: "Savings\n\u{202E}Fake line".into(),
        ..keygen()
    };
    let page = content::keygen(&sneaky);
    assert!(page.text().contains("Savings??Fake line"));
    for line in &page.lines {
        assert!(line.text.chars().count() <= COLUMNS, "{:?}", line.text);
        assert!(!line.text.contains(['\n', '\u{202E}']));
    }
}

#[test]
fn nostr_says_the_content_is_the_apps_word() {
    let nostr = SignSummary::Nostr {
        event_id: "ab".repeat(32),
        content: "gm".into(),
    };
    let text = content::sign(&nostr).text();
    assert!(joined(&text).contains(&"ab".repeat(32)));
    assert!(text.replace('\n', " ").contains("can't check"));
}

/// The keygen check fits one screen: nothing to scroll past to see the code and the question.
#[test]
fn keygen_fits_one_screen() {
    let page = content::keygen(&keygen());
    assert!(page.lines.len() <= signer_pi::screen::draw::BODY_LINES);
}

/// Each line of an address holds whole groups of four, so a group is never split.
#[test]
fn an_address_is_whole_groups_per_line() {
    let address = AddressSummary {
        address: P2TR.into(),
        index: 0,
    };
    let page = content::verify_address(&address);
    let lines: Vec<&str> = page
        .lines
        .iter()
        .filter(|l| l.tone == Tone::Strong)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(lines.concat().replace(' ', ""), P2TR);
    for line in lines {
        let groups: Vec<&str> = line.split(' ').collect();
        assert!(
            groups[..groups.len() - 1].iter().all(|g| g.len() == 4),
            "{line}"
        );
    }
}
