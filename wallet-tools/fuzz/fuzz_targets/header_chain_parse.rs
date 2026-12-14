//! This fuzz target feeds arbitrary 80-byte block headers to `ofw_wallet::HeaderChain`. It checks
//! that header parsing, PoW, MTP, and retarget checks never panic and keep the tip consistent.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_wallet::{expected_retarget_bits, Checkpoint, HeaderChain, WalletNetwork};

const NETWORKS: [WalletNetwork; 5] = [
    WalletNetwork::Main,
    WalletNetwork::Testnet3,
    WalletNetwork::Testnet4,
    WalletNetwork::Signet,
    WalletNetwork::Regtest,
];

fuzz_target!(|data: &[u8]| {
    if data.len() < 18 {
        return;
    }
    let net = NETWORKS[usize::from(data[0]) % NETWORKS.len()];
    let now_unix = (data[1] & 1 == 1)
        .then(|| u64::from_le_bytes(data[2..10].try_into().expect("8-byte timestamp")));
    let start_t = u32::from_le_bytes(data[10..14].try_into().expect("4-byte start time"));
    let end_t = u32::from_le_bytes(data[14..18].try_into().expect("4-byte end time"));
    let gen = Checkpoint::genesis(net);
    let _ = expected_retarget_bits(net, gen.bits, start_t, end_t);
    let headers: Vec<[u8; 80]> = data[18..]
        .chunks_exact(80)
        .take(64)
        .map(|chunk| chunk.try_into().expect("80-byte header"))
        .collect();
    let cp = if data[1] & 2 == 2 {
        Checkpoint::new(net, 2_016, gen.hash, gen.bits, start_t).unwrap_or(gen)
    } else {
        gen
    };
    let mut chain = HeaderChain::new(cp).expect("valid checkpoint");
    if chain
        .apply_headers_at_time(cp.height + 1, &headers, now_unix)
        .is_ok()
    {
        let (tip_h, tip_hash) = chain.tip();
        assert_eq!(tip_h, cp.height + headers.len() as u64);
        assert_eq!(chain.hash_at(tip_h), Some(tip_hash));
    }
});
