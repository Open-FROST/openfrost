use signer_pi::screen::text::{btc, group, inert, wrap_exact, wrap_words, NOT_SHOWN};

#[test]
fn inert_keeps_what_the_font_draws() {
    assert_eq!(inert("Family savings #2"), "Family savings #2");
    assert_eq!(inert("Größe café"), "Größe café");
}

/// Nothing from the app can start a line, move the cursor, hide text or reorder it.
#[test]
fn inert_replaces_everything_else() {
    let shown = |text: &str| inert(text).chars().filter(|c| *c == NOT_SHOWN).count();
    for sneaky in [
        "\n", "\r", "\t", "\x1b", "\x7f", "\u{85}", // controls, C0 and C1
        "\u{200B}", "\u{200F}", "\u{202E}", "\u{2066}", "\u{FEFF}", // invisible formatting
        "\u{A0}", "\u{AD}", // no-break space and soft hyphen, which look like nothing
        "🙂", "中", "\u{0301}", // what the font can't draw, combining marks included
    ] {
        assert_eq!(shown(sneaky), 1, "{sneaky:?}");
    }
    assert_eq!(inert("pay\nbob"), format!("pay{NOT_SHOWN}bob"));
}

#[test]
fn wrap_exact_keeps_every_character() {
    assert_eq!(wrap_exact("abcdefgh", 3), ["abc", "def", "gh"]);
    assert_eq!(wrap_exact("a  b", 2), ["a ", " b"]);
    assert_eq!(wrap_exact("", 3), [""]);
}

#[test]
fn wrap_words_breaks_at_spaces() {
    assert_eq!(
        wrap_words("Check it matches the app", 10),
        ["Check it", "matches", "the app"]
    );
    assert_eq!(
        wrap_words("abcdefghijkl xy", 5),
        ["abcde", "fghij", "kl xy"]
    );
}

#[test]
fn group_splits_into_fours() {
    assert_eq!(group("tb1qabcdefg", 4), "tb1q abcd efg");
    assert_eq!(group("abcd", 4), "abcd");
}

#[test]
fn btc_is_exact() {
    let btc = |sats| btc(bitcoin::Amount::from_sat(sats));
    assert_eq!(btc(1), "0.00000001 BTC");
    assert_eq!(btc(123_456_789), "1.23456789 BTC");
    assert_eq!(btc(2_100_000_000_000_000), "21000000.00000000 BTC");
}
