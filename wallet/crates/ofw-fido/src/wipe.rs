//! A wiping guard for library types that hold secrets but have no `Drop` of their own.

use core::fmt;
use core::mem::MaybeUninit;
use zeroize::Zeroize;

/// Holds a value with no `Drop` implementation and zeroes all of its bytes on drop.
///
/// Callers use the value only through the reference that [`Wiped::put`] lends, so the value never
/// moves out of the guard's storage.
pub(crate) struct Wiped<T> {
    slot: MaybeUninit<T>,
    #[cfg(test)]
    label: &'static str,
}

impl<T> Wiped<T> {
    /// Creates an empty guard after checking at compile time that `T` needs no drop.
    pub(crate) fn new(_label: &'static str) -> Self {
        const { assert!(!core::mem::needs_drop::<T>()) }
        Self {
            slot: MaybeUninit::uninit(),
            #[cfg(test)]
            label: _label,
        }
    }

    /// Moves `value` into the guard and lends it back.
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
        // Zeroing a one-element slice of `MaybeUninit<T>` wipes every byte, padding included.
        core::slice::from_mut(&mut self.slot).zeroize();
        #[cfg(test)]
        {
            let ptr = self.slot.as_ptr().cast::<u8>();
            let len = core::mem::size_of::<T>();
            // SAFETY: `zeroize` above initialized all `len` bytes of `self.slot` to zero, and
            // `self` stays live until `drop` returns.
            #[expect(unsafe_code)]
            let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
            test_hooks::record(self.label, bytes.iter().all(|&byte| byte == 0));
        }
    }
}

#[cfg(test)]
pub(crate) mod test_hooks {
    use std::cell::RefCell;

    thread_local! {
        static EVENTS: RefCell<Vec<(&'static str, bool)>> = const { RefCell::new(Vec::new()) };
    }

    /// Records that a guard named `label` dropped, and whether its bytes were all zero.
    pub(crate) fn record(label: &'static str, all_zero: bool) {
        EVENTS.with(|events| events.borrow_mut().push((label, all_zero)));
    }

    /// Takes every event recorded on this thread.
    pub(crate) fn take() -> Vec<(&'static str, bool)> {
        EVENTS.with(|events| std::mem::take(&mut *events.borrow_mut()))
    }
}
