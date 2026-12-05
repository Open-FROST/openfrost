//! This module records, for the unit tests, the bytes of each dropped `Secret` just before its
//! drop, and arms the `Secret`'s own drop hook, which keeps the bytes just after its wipe. Each
//! test thread keeps its own record.

use std::cell::RefCell;

use ofw_secret::{DropHook, DropSnapshot, Secret};

/// `Wiped` holds one buffer's bytes from before its drop, and the hook that its drop fills.
pub(crate) struct Wiped {
    pub(crate) before: Vec<u8>,
    after: DropHook,
}

impl Wiped {
    /// `after` gives what the `Secret`'s drop left in the buffer, once that drop has run.
    pub(crate) fn after(&self) -> DropSnapshot {
        let mut slot = self
            .after
            .lock()
            .expect("no test panicked while holding the hook");
        slot.take().expect("the Secret's drop ran its hook")
    }
}

thread_local! {
    static RECORD: RefCell<Vec<Wiped>> = const { RefCell::new(Vec::new()) };
}

/// `watch` copies the bytes of `secret`, which is about to drop, and arms its drop hook.
pub(crate) fn watch(secret: &mut Secret) {
    let before = secret.as_bytes().to_vec();
    let after = secret.record_on_drop();
    RECORD.with(|record| record.borrow_mut().push(Wiped { before, after }));
}

/// `take` gives every buffer watched on this thread since the last `take`.
pub(crate) fn take() -> Vec<Wiped> {
    RECORD.with(|record| record.take())
}
