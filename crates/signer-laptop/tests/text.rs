//! Text on the screen: app text shown inert, addresses in groups, amounts in BTC and sats.

use signer_laptop::text::{amount, grouped, inert, REPLACEMENT};

/// `text` with each `_` standing for the replacement mark.
fn marked(text: &str) -> String {
    text.replace('_', &REPLACEMENT.to_string())
}

#[test]
fn app_text_stays_on_one_line_in_the_order_it_was_sent() {
    assert_eq!(inert("Sav\u{202E}sgni\nFee: 0"), marked("Sav_sgni_Fee: 0"));
    assert_eq!(
        inert("a\u{200B}b\u{2066}c\u{FEFF}d\te\u{1b}[2J"),
        marked("a_b_c_d_e_[2J")
    );
    assert_eq!(inert("one\u{2028}two\u{85}three"), marked("one_two_three"));
}

#[test]
fn hidden_marks_show_as_marks() {
    assert_eq!(
        inert("soft\u{AD}hyphen tag\u{E0041} filler\u{3164}"),
        marked("soft_hyphen tag_ filler_")
    );
}

#[test]
fn one_accent_per_character_and_no_enclosing_marks() {
    assert_eq!(inert("Cafe\u{301}"), "Cafe\u{301}", "an accent stays");
    assert_eq!(inert("x\u{300}\u{300}\u{300}y"), marked("x\u{300}__y"));
    assert_eq!(inert("a\u{20DD}b\u{489}"), marked("a_b_"));
}

#[test]
fn ordinary_text_is_untouched() {
    assert_eq!(inert("Vault 2 ✓ 日本 Ünïcødé"), "Vault 2 ✓ 日本 Ünïcødé");
}

#[test]
fn addresses_read_in_groups_of_four() {
    assert_eq!(grouped("tb1qrecipient"), "tb1q reci pien t");
    assert_eq!(grouped("bc1p"), "bc1p");
    assert_eq!(grouped(""), "");
}

#[test]
fn amounts_show_in_btc_and_sats() {
    assert_eq!(amount(0), "0.00000000 BTC (0 sat)");
    assert_eq!(amount(999), "0.00000999 BTC (999 sat)");
    assert_eq!(amount(60_000), "0.00060000 BTC (60,000 sat)");
    assert_eq!(
        amount(2_100_000_000_000_000),
        "21000000.00000000 BTC (2,100,000,000,000,000 sat)"
    );
}
