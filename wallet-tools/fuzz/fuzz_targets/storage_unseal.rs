//! Fuzzes `ofw_storage::fuzz_unseal_state` on arbitrary bytes and on mutated valid `OFWS` v1
//! envelopes across generation AADs.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_storage::{fuzz_seal_empty, fuzz_unseal_state};

const KEY: [u8; 32] = [0x42; 32];
const NONCE: [u8; 12] = [0x24; 12];

fuzz_target!(|data: &[u8]| {
    let _ = fuzz_unseal_state(1, &KEY, data);
    if let Ok(mut env) = fuzz_seal_empty(1, &KEY, NONCE) {
        for (dst, &src) in env.iter_mut().zip(data.iter()) {
            *dst ^= src;
        }
        let _ = fuzz_unseal_state(1, &KEY, &env);
        let _ = fuzz_unseal_state(2, &KEY, &env);
    }
});
