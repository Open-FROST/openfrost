//! This fuzz target feeds arbitrary bytes to `ofw_wallet::verify_raw_tx`. It checks that decoding
//! never panics and that every accepted transaction satisfies CVE-2017-12842, block weight, and
//! deterministic txid invariants. It also checks that each accepted transaction re-encodes to its
//! exact input bytes, so the decoder accepts only the canonical encoding.

#![no_main]
#![forbid(unsafe_code)]

use bitcoin::consensus::serialize;
use libfuzzer_sys::fuzz_target;
use ofw_wallet::{verify_raw_tx, MAX_RAW_TX_BYTES};

fuzz_target!(|data: &[u8]| {
    let Ok(verified) = verify_raw_tx(data, None) else {
        return;
    };
    assert!(data.len() <= MAX_RAW_TX_BYTES);
    assert_eq!(verified.raw_bytes(), data);
    let tx = verified.transaction();
    assert_eq!(serialize(tx), data);
    assert_eq!(tx.compute_txid(), verified.txid());
    assert_ne!(tx.base_size(), 64);
    assert!(tx.base_size() <= 1_000_000);
    assert!(tx.weight().to_wu() <= 4_000_000);
    let again = verify_raw_tx(data, Some(tx.compute_txid()))
        .expect("re-verifying an accepted transaction with its own txid succeeds");
    assert_eq!(again.txid(), tx.compute_txid());
    assert_eq!(again.transaction().compute_wtxid(), tx.compute_wtxid());
});
