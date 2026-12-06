//! This crate holds secret byte buffers that never reallocate and wipe their memory on clear and
//! drop.
//!
//! [`Secret`] allocates a fixed capacity once at creation, refuses writes that exceed that
//! capacity, implements no `Clone` and formats as `Secret(..)` under [`std::fmt::Debug`]. The
//! volatile memory wipe lives in `ofw-os` and is re-exported here as [`wipe`], so this crate stays
//! free of `unsafe` code.
//!
//! # Test hook
//!
//! The `drop-hook` feature is for tests only. It adds `Secret::record_on_drop` and the `watch`
//! module. Other wallet crates use those items in unit tests to verify that a `Secret`'s own drop
//! wipes its buffer. The drop snapshot holds the buffer after the wipe, and dropping a snapshot
//! wipes its own bytes. `watch` keeps a copy from before the drop in a `Secret`, only in unit
//! tests. A crate enables the feature in `[dev-dependencies]` only, and `wallet/check.sh` fails
//! when a normal build has the feature. A build that asks for the feature by hand, such as one
//! with `--all-features`, includes the hook. A shipped build must never enable the feature.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fmt;
use std::io;

pub use ofw_os::wipe;

#[cfg(any(test, feature = "drop-hook"))]
pub mod watch;

/// This panic message carries no byte count, so a failed allocation never leaks a secret's length.
const ALLOC_PANIC: &str = "could not allocate the secret buffer";

/// This error text covers both allocation failure and overflow without any byte count.
const CAPACITY_ERROR_MSG: &str = "could not allocate the secret buffer or fit more bytes";

/// This is returned when a [`Secret`] can't allocate its capacity or a write would pass that
/// capacity.
///
/// The error carries no byte counts, so printing the error never leaks a secret's length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapacityError;

impl fmt::Display for CapacityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(CAPACITY_ERROR_MSG)
    }
}

impl std::error::Error for CapacityError {}

/// `DropSnapshot` holds a copy of a [`Secret`]'s backing buffer, made after the drop has wiped the
/// buffer. Dropping a `DropSnapshot` wipes only the snapshot's own `bytes` copy with [`wipe`]. The
/// snapshot can't repair a [`Secret`] that drops without a wipe.
///
/// It exists in this crate's tests, and in a build with the `drop-hook` feature, which only tests
/// enable.
#[cfg(any(test, feature = "drop-hook"))]
#[derive(Debug, PartialEq, Eq)]
pub struct DropSnapshot {
    /// This is the stored length after the wipe.
    pub len: usize,
    /// These are all the bytes of the backing buffer after the wipe.
    pub bytes: Vec<u8>,
}

#[cfg(test)]
std::thread_local! {
    /// This records the length and all-zero check observed when a `DropSnapshot` drops.
    static SNAPSHOT_WIPE: std::cell::Cell<Option<(usize, bool)>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "drop-hook"))]
impl Drop for DropSnapshot {
    fn drop(&mut self) {
        wipe(&mut self.bytes);
        #[cfg(test)]
        SNAPSHOT_WIPE.with(|slot| {
            slot.set(Some((
                self.bytes.len(),
                self.bytes.iter().all(|&byte| byte == 0),
            )));
        });
    }
}

/// `DropHook` is where a [`Secret`]'s drop puts its [`DropSnapshot`], after the wipe and before
/// the buffer is freed.
#[cfg(any(test, feature = "drop-hook"))]
pub type DropHook = std::sync::Arc<std::sync::Mutex<Option<DropSnapshot>>>;

/// This is a fixed-capacity byte buffer for secrets such as passwords, cookies and keys.
///
/// The buffer allocates its capacity once at creation and never reallocates, so stale copies
/// aren't left behind in freed heap blocks. Calling [`Secret::clear`] or dropping the value wipes
/// every byte of the backing allocation with [`wipe`]. `Secret` doesn't implement `Clone` or
/// `Display`, and its [`fmt::Debug`] prints `Secret(..)` only.
///
/// A copy of a secret would need a wipe of its own, so this code doesn't compile.
///
/// ```compile_fail
/// let secret = ofw_secret::Secret::from_bytes(b"rpc password");
/// let copy = secret.clone();
/// ```
///
/// Formatting a secret as text could send its bytes into a log, so `Secret` has no `Display`.
/// This code doesn't compile.
///
/// ```compile_fail
/// let secret = ofw_secret::Secret::from_bytes(b"rpc password");
/// let _ = format!("{}", secret);
/// ```
///
/// `==` on two slices stops at the first byte that differs, which leaks timing. So `Secret` has
/// no `PartialEq`, and this code doesn't compile either.
///
/// ```compile_fail
/// let secret = ofw_secret::Secret::from_bytes(b"rpc password");
/// let guess = ofw_secret::Secret::from_bytes(b"rpc passw0rd");
/// let same = secret == guess;
/// ```
pub struct Secret {
    bytes: Box<[u8]>,
    len: usize,
    #[cfg(any(test, feature = "drop-hook"))]
    on_drop: Option<DropHook>,
}

impl Secret {
    /// `try_with_capacity` allocates a zeroed buffer that holds at most `capacity` bytes and
    /// never reallocates.
    ///
    /// # Errors
    ///
    /// A failed allocation or a `capacity` past what the allocator accepts gives
    /// [`CapacityError`], without reporting the requested size.
    pub fn try_with_capacity(capacity: usize) -> Result<Self, CapacityError> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(capacity)
            .map_err(|_| CapacityError)?;
        bytes.resize(capacity, 0);
        Ok(Self {
            bytes: bytes.into_boxed_slice(),
            len: 0,
            #[cfg(any(test, feature = "drop-hook"))]
            on_drop: None,
        })
    }

    /// `with_capacity` allocates a zeroed buffer that holds at most `capacity` bytes and never
    /// reallocates.
    ///
    /// # Panics
    ///
    /// `with_capacity` panics with a fixed message when the allocation fails or `capacity`
    /// exceeds what the allocator accepts. The panic message holds no byte count.
    pub fn with_capacity(capacity: usize) -> Self {
        match Self::try_with_capacity(capacity) {
            Ok(secret) => secret,
            Err(CapacityError) => panic!("{ALLOC_PANIC}"),
        }
    }

    /// `from_bytes` allocates a buffer sized to `bytes` and copies `bytes` into the buffer. A
    /// caller who passes secret bytes must wipe the source, or lend the bytes from a [`Secret`].
    ///
    /// # Panics
    ///
    /// `from_bytes` panics with a fixed message when the allocation fails, like
    /// [`Secret::with_capacity`]. The panic message holds no byte count.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut secret = Self::with_capacity(bytes.len());
        secret.bytes.copy_from_slice(bytes);
        secret.len = bytes.len();
        secret
    }

    /// `zeroed` allocates a buffer that holds `len` zero bytes and has no room for more. Callers
    /// write its bytes in place through [`Secret::as_mut_bytes`].
    ///
    /// # Panics
    ///
    /// `zeroed` panics with a fixed message when the allocation fails or `len` exceeds what the
    /// allocator accepts, like [`Secret::with_capacity`]. The panic message holds no byte count.
    pub fn zeroed(len: usize) -> Self {
        let mut secret = Self::with_capacity(len);
        secret.len = len;
        secret
    }

    /// `push` appends one byte, or gives [`CapacityError`] when the buffer is full.
    ///
    /// `push` builds no array of its own, though the compiler may still keep `byte` in a register
    /// or a stack slot.
    pub fn push(&mut self, byte: u8) -> Result<(), CapacityError> {
        let slot = self.bytes.get_mut(self.len).ok_or(CapacityError)?;
        *slot = byte;
        self.len += 1;
        Ok(())
    }

    /// `push_bytes` appends `bytes`, or gives [`CapacityError`] without writing any byte when the
    /// remaining capacity is smaller than `bytes`. A caller who passes secret bytes must wipe the
    /// source, or lend the bytes from a [`Secret`].
    pub fn push_bytes(&mut self, bytes: &[u8]) -> Result<(), CapacityError> {
        let end = self.len.checked_add(bytes.len()).ok_or(CapacityError)?;
        if end > self.bytes.len() {
            return Err(CapacityError);
        }
        self.bytes[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }

    /// `as_bytes` exposes the bytes currently stored, for writing to a stream or encoder.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// `as_mut_bytes` lends the bytes currently stored, to change them in place. The buffer
    /// doesn't move, so the wipe on clear and drop still covers every byte written in place.
    pub fn as_mut_bytes(&mut self) -> &mut [u8] {
        &mut self.bytes[..self.len]
    }

    /// `len` gives how many bytes are currently stored.
    pub fn len(&self) -> usize {
        self.len
    }

    /// `is_empty` says whether zero bytes are currently stored.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// `capacity` gives the fixed capacity chosen at creation.
    pub fn capacity(&self) -> usize {
        self.bytes.len()
    }

    /// `clear` wipes every byte of the backing buffer with [`wipe`] and sets the length to zero.
    pub fn clear(&mut self) {
        wipe(&mut self.bytes);
        self.len = 0;
    }

    #[cfg(test)]
    fn backing_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// `record_on_drop` asks the drop of this `Secret` to put a [`DropSnapshot`] of the wiped
    /// buffer in the hook it gives. A test calls `record_on_drop` before the drop, and reads the
    /// hook when the drop ends.
    ///
    /// It exists in this crate's tests, and with the `drop-hook` feature, which only tests
    /// enable. The snapshot copies the buffer after the wipe, so a working wipe gives only zeros.
    #[cfg(any(test, feature = "drop-hook"))]
    pub fn record_on_drop(&mut self) -> DropHook {
        let hook = std::sync::Arc::new(std::sync::Mutex::new(None));
        self.on_drop = Some(std::sync::Arc::clone(&hook));
        hook
    }
}

impl io::Write for Secret {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.push_bytes(buf)
            .map(|()| buf.len())
            .map_err(|error| io::Error::new(io::ErrorKind::WriteZero, error))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
        #[cfg(any(test, feature = "drop-hook"))]
        // A panic here during an unwind would abort the test run, so a poisoned lock skips the
        // snapshot, and the test then fails on the missing snapshot.
        if let Some(hook) = self.on_drop.take() {
            if let Ok(mut slot) = hook.lock() {
                *slot = Some(DropSnapshot {
                    len: self.len,
                    bytes: self.bytes.to_vec(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use super::{CapacityError, DropSnapshot, Secret, ALLOC_PANIC, CAPACITY_ERROR_MSG};

    #[test]
    fn debug_never_shows_the_secret_bytes() {
        let empty = Secret::with_capacity(16);
        assert_eq!(format!("{empty:?}"), "Secret(..)");
        assert_eq!(format!("{empty:#?}"), "Secret(..)");

        let secret = Secret::from_bytes(b"hunter2-rpc-password");
        let compact = format!("{secret:?}");
        let pretty = format!("{secret:#?}");
        assert_eq!(compact, "Secret(..)");
        assert_eq!(pretty, "Secret(..)");
        assert!(!compact.contains("hunter2"));
        assert!(!pretty.contains("hunter2"));
    }

    /// This marks the bytes past a secret's length, so a test shows that a wipe reaches the whole
    /// buffer and not only the stored bytes.
    const STALE: u8 = 0xA5;

    #[test]
    fn clear_wipes_every_byte_of_the_backing_buffer() {
        const CAPACITY: usize = 16;
        const FIXTURE: &[u8] = b"open sesame";

        let mut secret = Secret::with_capacity(CAPACITY);
        secret
            .push_bytes(FIXTURE)
            .expect("the secret fits in capacity");
        let stored = secret.len();
        assert_eq!(&secret.backing_bytes()[..stored], FIXTURE);
        secret.bytes[stored..].fill(STALE);

        let addr = secret.backing_bytes().as_ptr();
        secret.clear();

        assert!(secret.is_empty());
        assert_eq!(secret.len(), 0);
        assert_eq!(secret.capacity(), CAPACITY);
        assert_eq!(secret.backing_bytes().as_ptr(), addr);
        assert_eq!(secret.backing_bytes(), &[0; CAPACITY]);
    }

    #[test]
    fn drop_wipes_every_byte_of_the_backing_buffer() {
        const CAPACITY: usize = 16;
        const FIXTURE: &[u8] = b"open sesame";

        let mut secret = Secret::with_capacity(CAPACITY);
        secret
            .push_bytes(FIXTURE)
            .expect("the secret fits in capacity");
        let stored = secret.len();
        assert_eq!(&secret.backing_bytes()[..stored], FIXTURE);
        secret.bytes[stored..].fill(STALE);

        let hook = secret.record_on_drop();
        drop(secret);

        let recorded = hook
            .lock()
            .expect("test lock isn't poisoned")
            .take()
            .expect("Drop ran the test hook before freeing the buffer");
        assert_eq!(
            recorded,
            DropSnapshot {
                len: 0,
                bytes: vec![0; CAPACITY],
            }
        );
    }

    #[test]
    fn drop_wipes_during_panic_unwind() {
        const CAPACITY: usize = 16;
        const FIXTURE: &[u8] = b"unwind-token";

        let mut secret = Secret::with_capacity(CAPACITY);
        secret
            .push_bytes(FIXTURE)
            .expect("the secret fits in capacity");
        let stored = secret.len();
        assert_eq!(&secret.backing_bytes()[..stored], FIXTURE);
        secret.bytes[stored..].fill(STALE);
        let hook = secret.record_on_drop();

        let result = catch_unwind(AssertUnwindSafe(move || {
            let _held = secret;
            panic!("simulated failure");
        }));
        assert!(result.is_err());

        let recorded = hook
            .lock()
            .expect("test lock isn't poisoned")
            .take()
            .expect("Drop ran during unwinding");
        assert_eq!(
            recorded,
            DropSnapshot {
                len: 0,
                bytes: vec![0; CAPACITY],
            }
        );
    }

    #[test]
    fn buffer_never_reallocates_and_refuses_overflow_without_partial_writes() {
        let mut secret = Secret::with_capacity(8);
        let start = secret.backing_bytes().as_ptr();

        assert_eq!(secret.push_bytes(b"abcd"), Ok(()));
        assert_eq!(secret.as_bytes(), b"abcd");
        assert_eq!(secret.backing_bytes().as_ptr(), start);

        assert_eq!(secret.push_bytes(b"efghi"), Err(CapacityError));
        assert_eq!(secret.as_bytes(), b"abcd");
        assert_eq!(&secret.backing_bytes()[4..], &[0; 4]);
        assert_eq!(secret.backing_bytes().as_ptr(), start);
        assert_eq!(secret.capacity(), 8);

        assert_eq!(secret.push(b'e'), Ok(()));
        assert_eq!(secret.push_bytes(b"fgh"), Ok(()));
        assert_eq!(secret.as_bytes(), b"abcdefgh");
        assert_eq!(secret.push(b'i'), Err(CapacityError));
        assert_eq!(secret.backing_bytes().as_ptr(), start);
    }

    #[test]
    fn clear_allows_reuse_without_leaving_tail_bytes() {
        let mut secret = Secret::with_capacity(8);
        let start = secret.backing_bytes().as_ptr();
        secret.push_bytes(b"12345678").expect("fits");
        secret.clear();
        secret.push_bytes(b"abc").expect("fits after clear");
        assert_eq!(secret.as_bytes(), b"abc");
        assert_eq!(&secret.backing_bytes()[..3], b"abc");
        assert_eq!(&secret.backing_bytes()[3..], &[0; 5]);
        assert_eq!(secret.backing_bytes().as_ptr(), start);
    }

    #[test]
    fn write_trait_appends_and_rejects_overflow() {
        let mut secret = Secret::with_capacity(6);
        assert_eq!(secret.write(b"ab").expect("write fits"), 2);
        write!(&mut secret, "{}", 123).expect("formatted write fits");
        assert_eq!(secret.as_bytes(), b"ab123");
        let err = secret.write(b"xy").expect_err("write past capacity fails");
        assert_eq!(err.kind(), std::io::ErrorKind::WriteZero);
        assert_eq!(secret.as_bytes(), b"ab123");
        assert_eq!(secret.backing_bytes(), b"ab123\0");
        assert_eq!(secret.write(b"").expect("empty write succeeds"), 0);
        secret.flush().expect("flush succeeds");
    }

    #[test]
    fn write_fmt_keeps_earlier_pieces_when_a_later_piece_overflows() {
        const CAPACITY: usize = 5;
        const FIRST: &str = "abc";
        const SECOND: &str = "def";

        let mut secret = Secret::with_capacity(CAPACITY);
        let err = write!(&mut secret, "{FIRST}{SECOND}")
            .expect_err("second formatted piece overflows capacity");
        assert_eq!(err.kind(), std::io::ErrorKind::WriteZero);
        assert_eq!(err.to_string(), CAPACITY_ERROR_MSG);
        assert_eq!(secret.as_bytes(), FIRST.as_bytes());
        assert_eq!(secret.backing_bytes(), b"abc\0\0");
    }

    #[test]
    fn zeroed_starts_full_of_zero_bytes() {
        let mut secret = Secret::zeroed(6);
        assert_eq!(secret.len(), 6);
        assert_eq!(secret.capacity(), 6);
        assert_eq!(secret.as_bytes(), &[0; 6]);
        assert_eq!(secret.push(b'x'), Err(CapacityError));
    }

    #[test]
    fn as_mut_bytes_changes_the_stored_bytes_in_place() {
        let mut secret = Secret::with_capacity(8);
        secret.push_bytes(b"abc").expect("fits");
        let start = secret.backing_bytes().as_ptr();

        let lent = secret.as_mut_bytes();
        assert_eq!(lent.len(), 3);
        lent.copy_from_slice(b"xyz");

        assert_eq!(secret.as_bytes(), b"xyz");
        assert_eq!(secret.backing_bytes().as_ptr(), start);
        let hook = secret.record_on_drop();
        drop(secret);
        let recorded = hook
            .lock()
            .expect("test lock isn't poisoned")
            .take()
            .expect("Drop ran");
        assert_eq!(
            recorded,
            DropSnapshot {
                len: 0,
                bytes: vec![0; 8],
            }
        );
    }

    #[test]
    fn zero_capacity_buffer_holds_nothing() {
        let mut secret = Secret::with_capacity(0);
        assert!(secret.is_empty());
        assert_eq!(secret.capacity(), 0);
        assert_eq!(secret.as_bytes(), b"");
        assert_eq!(secret.push_bytes(b""), Ok(()));
        assert_eq!(secret.push(b'x'), Err(CapacityError));
        let hook = secret.record_on_drop();
        secret.clear();
        drop(secret);
        let recorded = hook
            .lock()
            .expect("test lock isn't poisoned")
            .take()
            .expect("Drop ran");
        assert_eq!(
            recorded,
            DropSnapshot {
                len: 0,
                bytes: Vec::new(),
            }
        );
    }

    #[test]
    fn try_with_capacity_refuses_overflowing_sizes() {
        const PAST_ISIZE_MAX: usize = isize::MAX as usize + 1;
        for size in [usize::MAX, PAST_ISIZE_MAX] {
            let err = Secret::try_with_capacity(size).unwrap_err();
            assert_eq!(err, CapacityError);
            assert_eq!(err.to_string(), CAPACITY_ERROR_MSG);
            assert_eq!(format!("{err:?}"), "CapacityError");
            assert_eq!(format!("{err:#?}"), "CapacityError");
        }
        let secret = Secret::try_with_capacity(4).expect("small allocation succeeds");
        assert_eq!(secret.capacity(), 4);
        assert!(secret.is_empty());
        assert_eq!(secret.backing_bytes(), &[0; 4]);
    }

    #[test]
    fn dropping_a_drop_snapshot_wipes_its_bytes() {
        const LEN: usize = 6;
        let snapshot = DropSnapshot {
            len: LEN,
            bytes: vec![STALE; LEN],
        };
        super::SNAPSHOT_WIPE.with(|slot| slot.set(None));
        drop(snapshot);
        assert_eq!(
            super::SNAPSHOT_WIPE.with(std::cell::Cell::get),
            Some((LEN, true))
        );
    }

    #[test]
    fn with_capacity_and_zeroed_panic_with_a_fixed_message_on_overflow() {
        let cases: [fn(usize) -> Secret; 2] = [Secret::with_capacity, Secret::zeroed];
        for make in cases {
            let payload = catch_unwind(|| {
                let _ = make(usize::MAX);
            })
            .expect_err("overflowing capacity panics");
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .expect("panic payload is text");
            assert_eq!(message, ALLOC_PANIC);
        }
    }
}
