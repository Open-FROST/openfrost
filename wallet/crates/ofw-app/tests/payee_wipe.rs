//! Check recipient replacement before the allocator releases the bytes.
#![cfg(target_os = "macos")]

#[path = "../../ofw-mac/tests/common/wipe_scan.rs"]
mod wipe_scan;

use ofw_app::send::Payee;
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

#[test]
fn replacing_a_payee_wipes_the_link_and_amount() {
    let leaked = frees_unwiped_secret(|| {
        let mut recipient = Payee::default();
        recipient.address = secret_string();
        recipient.amount = secret_string();
        assert!(secret_is_live());
        drop(std::mem::take(&mut recipient));
        assert!(!secret_is_live());
    });
    assert!(!leaked);
}
