//! This fuzz target feeds arbitrary bytes to `ofw_keyslot::PendingRecord::parse`, as given and with
//! a corrected digest, so inputs reach the fields behind it. It checks that parsing never panics,
//! that every accepted record fits its caps, and that it serializes back to the same bytes.

#![no_main]
#![forbid(unsafe_code)]

use bitcoin::hashes::{sha256, Hash};
use libfuzzer_sys::fuzz_target;
use ofw_keyslot::{PendingRecord, MAX_PENDING_ENTRIES, MAX_PENDING_LEN, PENDING_DIGEST_LEN};

fuzz_target!(|data: &[u8]| {
    check(data);
    if let Some(body_len) = data.len().checked_sub(PENDING_DIGEST_LEN) {
        let mut sealed = data[..body_len].to_vec();
        let digest = sha256::Hash::hash(&sealed);
        sealed.extend_from_slice(digest.as_byte_array());
        check(&sealed);
    }
});

fn check(data: &[u8]) {
    let Ok(record) = PendingRecord::parse(data) else {
        return;
    };
    assert!(data.len() <= MAX_PENDING_LEN);
    assert!((1..=MAX_PENDING_ENTRIES).contains(&record.entries().len()));
    assert_eq!(record.to_bytes(), data);
}
