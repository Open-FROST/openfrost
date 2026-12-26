use super::{fixtures::*, prepare::ranged};
use crate::{convert, CoreLimits};
use ofw_wallet::{KeychainKind, MAX_SNAPSHOT_BYTES};

const READS_PER_ATTEMPT: usize = 2;

#[test]
fn c3_calls_cover_old_headers_and_fresh_confirmations_after_retry() {
    const HEADER_BYTES: usize = 80;
    const MIN_ANCHORED_BYTES: usize = 32 + 4 + 60 + 1 + 8 + 32;
    let limits = CoreLimits::default();
    let headers = MAX_SNAPSHOT_BYTES / HEADER_BYTES;
    let records = MAX_SNAPSHOT_BYTES / MIN_ANCHORED_BYTES;
    let calls = headers + READS_PER_ATTEMPT * records * 2;
    assert!(limits.max_rpc_calls_per_sync > limits.max_scan_attempts * calls);
}

#[test]
fn c3_bytes_cover_two_full_reads_at_each_tip() {
    let limits = CoreLimits::default();
    let reads = limits.max_scan_attempts * READS_PER_ATTEMPT;
    assert!(limits.max_tx_bytes_per_sync >= reads * MAX_SNAPSHOT_BYTES);
}

#[test]
fn c3_default_limits_fit_near_cap_discovery_and_tip_change() {
    const PAYMENTS: u8 = 5;
    const OVERHEAD: usize = 512;
    let padding = MAX_SNAPSHOT_BYTES / PAYMENTS as usize - OVERHEAD;
    let w = ranged();
    let script = w.derivation().script_at(KeychainKind::External, 0).unwrap();
    let mut c = client(6);
    for i in 1..=PAYMENTS {
        let tx = payment(&[prev(i)], 100, script.clone(), padding);
        c.add(&tx, Some((i.into(), hash(i))));
    }
    // The range grows at the first tip. The replacement tip shares all five payments.
    let mut next = c.info.clone();
    next.best_block_hash = convert::rpc_hash(hash(66));
    c.tips.extend([c.info.clone(), next]);
    let mut r = Run::new(w, c);
    r.sync().unwrap();
    assert_eq!(r.live.tip(), (6, hash(66)));
    assert_eq!(r.live.balance().confirmed_sats, 500);
    assert!(r.store.0.len() > MAX_SNAPSHOT_BYTES - OVERHEAD * PAYMENTS as usize);
    let calls = &r.sync.backend.calls;
    assert_eq!(
        calls.iter().filter(|&&s| s == "rpc.listsinceblock").count(),
        3
    );
    roundtrip(&r.live);
}
