//! These tests check that descriptor input refuses secret keys even behind decoy candidates.

#![forbid(unsafe_code)]

use ofw_wallet::{WalletDescriptor, WalletError, WalletNetwork};

const MAIN_WIF: &str = "KwDiBf89QgGbjEhKnhXJuH7LrciVrZi3qYjgd9M7rFU73sVHnoWn";
const MAIN_XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";

fn parse_main(text: &str) -> Result<WalletDescriptor, WalletError> {
    WalletDescriptor::parse(text, WalletNetwork::Main)
}

#[test]
fn secrets_behind_256_decoy_windows_are_refused() {
    let flood = "K".repeat(256);
    let inputs = [
        format!("tr({flood}{MAIN_WIF})"),
        format!("tr({flood}{} {MAIN_WIF})", "1".repeat(51)),
        format!("tr({flood}{MAIN_XPRV})"),
    ];
    for text in &inputs {
        assert_eq!(parse_main(text), Err(WalletError::PrivateKeyRefused));
    }
}

#[test]
fn an_exhausted_decode_budget_refuses_the_input() {
    let decoys = "Kw".repeat(300);
    for text in [format!("tr({decoys})"), format!("tr({decoys}{MAIN_WIF})")] {
        assert_eq!(parse_main(&text), Err(WalletError::PrivateKeyRefused));
    }
}

#[test]
fn base58_floods_without_wif_prefixes_stay_ordinary_parse_errors() {
    for flood in ["K".repeat(2_000), "5".repeat(2_000), "c".repeat(2_000)] {
        let text = format!("tr({flood})");
        assert_eq!(parse_main(&text), Err(WalletError::InvalidDescriptor));
    }
}
