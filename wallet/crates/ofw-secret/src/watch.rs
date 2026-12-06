//! This module records watched [`Secret`] buffers for unit tests. Before a `Secret` drops,
//! [`watch`] copies its stored bytes into a `Secret` and arms its drop hook. When the `Secret`
//! drops, the hook saves the buffer after the wipe. Each test thread keeps its own record.
//!
//! The module exists in this crate's tests and under the `drop-hook` feature, which only tests
//! enable.

use std::cell::RefCell;

use crate::{DropHook, DropSnapshot, Secret};

/// `Wiped` holds one buffer's bytes from before its drop in a [`Secret`], and the hook that its
/// drop fills.
pub struct Wiped {
    before: Secret,
    after: DropHook,
}

impl Wiped {
    /// `before` gives the stored bytes copied from the `Secret` when [`watch`] armed the hook.
    pub fn before(&self) -> &[u8] {
        self.before.as_bytes()
    }

    /// `after` gives what the `Secret`'s drop left in the buffer, once that drop has run.
    ///
    /// # Panics
    ///
    /// `after` panics if the `Secret` hasn't dropped, if `after` ran earlier, or if a thread
    /// panicked while holding the hook's lock.
    pub fn after(&self) -> DropSnapshot {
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

/// `watch` copies the stored bytes of `secret` into a [`Secret`] and arms its drop hook.
pub fn watch(secret: &mut Secret) {
    let before = Secret::from_bytes(secret.as_bytes());
    let after = secret.record_on_drop();
    RECORD.with(|record| record.borrow_mut().push(Wiped { before, after }));
}

/// `take` gives every buffer watched on this thread since the previous call.
pub fn take() -> Vec<Wiped> {
    RECORD.with(|record| record.take())
}

#[cfg(test)]
mod tests {
    use super::{take, watch};
    use crate::{DropSnapshot, Secret};

    #[test]
    fn watch_records_bytes_before_drop_and_zeros_after_drop() {
        take();
        let mut secret = Secret::from_bytes(b"cookie-value");
        watch(&mut secret);
        drop(secret);

        let record = take();
        assert_eq!(record.len(), 1);
        assert_eq!(record[0].before(), b"cookie-value");
        assert_eq!(
            record[0].after(),
            DropSnapshot {
                len: 0,
                bytes: vec![0; 12],
            }
        );
        assert!(take().is_empty());
    }

    #[test]
    fn dropping_wiped_wipes_its_before_copy() {
        const FIXTURE: &[u8] = b"cookie-value";
        take();
        let mut secret = Secret::from_bytes(FIXTURE);
        watch(&mut secret);
        drop(secret);

        let mut record = take();
        assert_eq!(record.len(), 1);
        assert_eq!(record[0].before(), FIXTURE);
        let before_hook = record[0].before.record_on_drop();
        drop(record);

        let recorded = before_hook
            .lock()
            .expect("test lock isn't poisoned")
            .take()
            .expect("dropping Wiped dropped its before Secret");
        assert_eq!(
            recorded,
            DropSnapshot {
                len: 0,
                bytes: vec![0; FIXTURE.len()],
            }
        );
    }
}
