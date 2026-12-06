//! Wiping guards for third-party types that need no `Drop` implementation.

use core::fmt;
use core::mem::MaybeUninit;
use zeroize::Zeroize;

/// Holds a value with no `Drop` implementation inside `MaybeUninit` and zeroes its bytes on drop.
pub(crate) struct Wiped<T> {
    slot: MaybeUninit<T>,
    #[cfg(test)]
    label: &'static str,
}

impl<T> Wiped<T> {
    /// Creates an empty wiping slot after checking at compile time that `T` needs no drop.
    pub(crate) fn new(#[cfg_attr(not(test), allow(unused_variables))] label: &'static str) -> Self {
        const { assert!(!core::mem::needs_drop::<T>()) }
        Self {
            slot: MaybeUninit::uninit(),
            #[cfg(test)]
            label,
        }
    }

    /// Writes `value` into the slot and lends a mutable reference backed by the wiped storage.
    #[inline(always)]
    pub(crate) fn put(&mut self, value: T) -> &mut T {
        self.slot.write(value)
    }
}

impl<T> fmt::Debug for Wiped<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Wiped(..)")
    }
}

impl<T> Drop for Wiped<T> {
    fn drop(&mut self) {
        // Zeroing a one-element slice of `MaybeUninit<T>` wipes every byte including padding.
        core::slice::from_mut(&mut self.slot).zeroize();
        #[cfg(test)]
        {
            let ptr = self.slot.as_ptr().cast::<u8>();
            let len = core::mem::size_of::<T>();
            // SAFETY: `[MaybeUninit<T>]::zeroize` initialized all `len` bytes of `self.slot`
            // to zero, and `self` remains live until `Drop::drop` returns.
            #[allow(unsafe_code)]
            let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
            test_hooks::record_wiped_bytes(self.label, bytes);
        }
    }
}

#[cfg(test)]
pub(crate) mod test_hooks {
    use std::cell::RefCell;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct WipeEvent {
        pub(crate) kind: &'static str,
        pub(crate) len: usize,
        pub(crate) all_zero: bool,
    }

    thread_local! {
        static EVENTS: RefCell<Vec<WipeEvent>> = const { RefCell::new(Vec::new()) };
    }

    pub(crate) fn clear() {
        EVENTS.with(|events| events.borrow_mut().clear());
    }

    pub(crate) fn take() -> Vec<WipeEvent> {
        EVENTS.with(|events| std::mem::take(&mut *events.borrow_mut()))
    }

    pub(crate) fn record_wiped_bytes(kind: &'static str, bytes: &[u8]) {
        let all_zero = bytes.iter().all(|&byte| byte == 0);
        record(kind, bytes.len(), all_zero);
    }

    pub(crate) fn record(kind: &'static str, len: usize, all_zero: bool) {
        EVENTS.with(|events| {
            events.borrow_mut().push(WipeEvent {
                kind,
                len,
                all_zero,
            });
        });
    }

    /// Zero-sized test marker placed after a `Secret` field so drop order records when it wiped.
    pub(crate) struct DropTrace(pub(crate) &'static str);

    impl Drop for DropTrace {
        fn drop(&mut self) {
            record(self.0, 0, true);
        }
    }
}

#[cfg(test)]
mod tests;
