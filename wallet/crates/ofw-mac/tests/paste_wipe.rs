//! Regression test proving that a pasteboard read whose paste token changed during the read wipes
//! the text it read and keeps none of it.

use std::cell::Cell;

use ofw_mac::secure_keys::read_paste_guarded;
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

#[path = "common/wipe_scan.rs"]
mod wipe_scan;

#[test]
fn a_paste_read_whose_token_changed_wipes_its_text() {
    let token = Cell::new(1u64);
    let (mut read, mut kept) = (false, true);
    let leaked = frees_unwiped_secret(|| {
        let shifted = read_paste_guarded(
            || Some(token.get()),
            || {
                read = true;
                token.set(2);
                Ok(Some(secret_string()))
            },
        );
        assert!(shifted.is_none(), "the changed token refuses the paste");
        kept = secret_is_live();
    });
    assert!(read, "the pasteboard was read");
    assert!(!leaked, "the refused text was freed unwiped");
    assert!(!kept, "the refused text stays live");
}
