//! This fuzz target feeds arbitrary UTF-8 JSON Lines to `ofw_wallet::LabelStore::import_jsonl`.
//! It checks that parsing never panics and that exported JSON Lines re-import deterministically.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_wallet::{LabelStore, WalletNetwork};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for net in [WalletNetwork::Main, WalletNetwork::Regtest] {
        let mut store = LabelStore::new();
        if store.import_jsonl(text, net).is_err() {
            assert!(store.is_empty());
            continue;
        }
        let exported = store.export_jsonl();
        let mut again = LabelStore::new();
        let _ = again
            .import_jsonl(&exported, net)
            .expect("exported BIP-329 JSONL parses back");
        assert_eq!(again.export_jsonl(), exported);
    }
});
