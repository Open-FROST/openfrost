//! Fuzzes `ofw_storage::fuzz_decode_plaintext` on arbitrary bytes and verifies deterministic
//! re-encoding whenever an `OFWL` v1 payload parses.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_storage::fuzz_decode_plaintext;

fuzz_target!(|data: &[u8]| {
    let _ = fuzz_decode_plaintext(data);
});
