//! Fuzzes `ofw_storage::fuzz_unseal_state` on raw inputs, mutated envelopes and valid-tag logs.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_storage::{fuzz_seal_empty, fuzz_seal_raw, fuzz_unseal_state};

const KEY: [u8; 32] = [0x42; 32];
const NONCE: [u8; 12] = [0x24; 12];
const MAX_RAW_FUZZ_PT: usize = 65_536;

fuzz_target!(|data: &[u8]| {
    let _ = fuzz_unseal_state(1, &KEY, data);
    if let Ok(mut env) = fuzz_seal_empty(1, &KEY, NONCE) {
        for (dst, &src) in env.iter_mut().zip(data.iter()) {
            *dst ^= src;
        }
        let _ = fuzz_unseal_state(1, &KEY, &env);
        assert!(fuzz_unseal_state(2, &KEY, &env).is_err());
    }
    let slice = &data[..data.len().min(MAX_RAW_FUZZ_PT)];
    let tagged = fuzz_seal_raw(1, &KEY, NONCE, slice);
    let _ = fuzz_unseal_state(1, &KEY, &tagged);
    assert!(fuzz_unseal_state(2, &KEY, &tagged).is_err());
});
