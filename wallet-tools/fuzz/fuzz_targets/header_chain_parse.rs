//! This fuzz target feeds arbitrary 80-byte block headers to `ofw_wallet::HeaderChain`. It checks
//! that header parsing, PoW, MTP, and retarget checks never panic and keep the tip consistent.
//!
//! In checkpoint mode the checkpoint takes its hash from the parent field of the first header. Every
//! batch then links to the checkpoint, so the fuzzed prior timestamps reach the Median-Time-Past
//! check.

#![no_main]
#![forbid(unsafe_code)]

use bitcoin::hashes::Hash;
use bitcoin::BlockHash;
use libfuzzer_sys::fuzz_target;
use ofw_wallet::{expected_retarget_bits, Checkpoint, HeaderChain, WalletNetwork, PRIOR_TIMES_LEN};

const NETWORKS: [WalletNetwork; 5] = [
    WalletNetwork::Main,
    WalletNetwork::Testnet3,
    WalletNetwork::Testnet4,
    WalletNetwork::Signet,
    WalletNetwork::Regtest,
];
const PRIOR_OFFSET: usize = 18;
const HEADERS_OFFSET: usize = PRIOR_OFFSET + 4 * PRIOR_TIMES_LEN;

fn le_u32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().expect("4-byte field"))
}

/// Reads the parent block hash field of a raw 80-byte header.
fn parent_hash(header: &[u8; 80]) -> BlockHash {
    BlockHash::from_byte_array(header[4..36].try_into().expect("32-byte hash"))
}

fuzz_target!(|data: &[u8]| {
    if data.len() < HEADERS_OFFSET {
        return;
    }
    let net = NETWORKS[usize::from(data[0]) % NETWORKS.len()];
    let now_unix = (data[1] & 1 == 1)
        .then(|| u64::from_le_bytes(data[2..10].try_into().expect("8-byte timestamp")));
    let (start_t, end_t) = (le_u32(data, 10), le_u32(data, 14));
    let prior_times = std::array::from_fn(|i| le_u32(data, PRIOR_OFFSET + 4 * i));
    let gen = Checkpoint::genesis(net);
    let _ = expected_retarget_bits(net, gen.bits(), start_t, end_t);
    let headers: Vec<[u8; 80]> = data[HEADERS_OFFSET..]
        .chunks_exact(80)
        .take(64)
        .map(|chunk| chunk.try_into().expect("80-byte header"))
        .collect();
    let cp = if data[1] & 2 == 2 {
        let hash = headers.first().map_or(gen.hash(), parent_hash);
        Checkpoint::new(net, 2_016, hash, gen.bits(), start_t, prior_times).unwrap_or(gen)
    } else {
        gen
    };
    let mut chain = HeaderChain::new(cp);
    if chain
        .apply_headers_at_time(cp.height() + 1, &headers, now_unix)
        .is_ok()
    {
        let (tip_h, tip_hash) = chain.tip();
        assert_eq!(tip_h, cp.height() + headers.len() as u64);
        assert_eq!(chain.hash_at(tip_h), Some(tip_hash));
    }
});
