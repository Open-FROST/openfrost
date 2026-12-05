//! This module records, for the unit tests, the bytes of each wiped buffer just before and just
//! after its wipe. Each test thread keeps its own record.

use std::cell::RefCell;

/// `Wiped` holds one buffer's bytes from both sides of its wipe.
pub(crate) struct Wiped {
    pub(crate) before: Vec<u8>,
    pub(crate) after: Vec<u8>,
}

thread_local! {
    static RECORD: RefCell<Vec<Wiped>> = const { RefCell::new(Vec::new()) };
}

/// `snapshot` copies a buffer's bytes before its wipe.
pub(crate) fn snapshot(bytes: &[u8]) -> Vec<u8> {
    bytes.to_vec()
}

/// `record` keeps a buffer's bytes from before its wipe and from after the wipe.
pub(crate) fn record(before: Vec<u8>, after: &[u8]) {
    let after = after.to_vec();
    RECORD.with(|record| record.borrow_mut().push(Wiped { before, after }));
}

/// `take` gives every buffer wiped on this thread since the last `take`.
pub(crate) fn take() -> Vec<Wiped> {
    RECORD.with(|record| record.take())
}
