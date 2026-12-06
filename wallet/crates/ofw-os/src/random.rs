//! This module reads the OS's randomness through `getentropy(2)`.

use std::ffi::{c_int, c_void};
use std::io;

/// `getentropy` fills at most this many bytes per call, on macOS and on Linux.
const GETENTROPY_MAX: usize = 256;

// SAFETY: this matches the C prototype `int getentropy(void *buf, size_t len)`, which macOS
// declares in <sys/random.h> and glibc and musl declare in <unistd.h>. The C library that the
// standard library already links provides the symbol.
unsafe extern "C" {
    fn getentropy(buf: *mut c_void, len: usize) -> c_int;
}

/// `random_bytes` fills `buf` with random bytes from the operating system.
///
/// The bytes come from the kernel's generator, through `getentropy(2)` in chunks of at most 256
/// bytes, and are fit for keys, nonces and masks. No generator in this process stretches them. An
/// empty `buf` needs no call.
///
/// # Errors
///
/// `random_bytes` retries a chunk when a signal interrupts `getentropy(2)` with `EINTR`. Any other
/// failed call returns the OS's error. `buf` may then hold some random bytes and some of its old
/// contents, so callers must not use those bytes.
pub fn random_bytes(buf: &mut [u8]) -> io::Result<()> {
    for chunk in buf.chunks_mut(GETENTROPY_MAX) {
        retry_interrupted(|| fill_chunk(chunk))?;
    }
    Ok(())
}

/// `retry_interrupted` repeats `call` while the call fails with `Interrupted` and returns any
/// other result.
fn retry_interrupted(mut call: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    loop {
        match call() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            result => return result,
        }
    }
}

/// `fill_chunk` fills `chunk` through one `getentropy(2)` call.
fn fill_chunk(chunk: &mut [u8]) -> io::Result<()> {
    // SAFETY: `chunk` is valid for writes of `chunk.len()` bytes for the whole call. `getentropy`
    // writes at most `chunk.len()` bytes, refuses lengths past `GETENTROPY_MAX` with `EIO` and
    // keeps no pointer after the call returns.
    let status = unsafe { getentropy(chunk.as_mut_ptr().cast(), chunk.len()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::retry_interrupted;

    /// `EIO` is 5 on both macOS and Linux.
    const EIO: i32 = 5;

    /// This test fails twice with `Interrupted` before the third call succeeds.
    const INTERRUPTS_BEFORE_OK: usize = 2;

    /// This test fails once with `Interrupted` before the second call returns another error.
    const INTERRUPTS_BEFORE_ERR: usize = 1;

    #[test]
    fn retry_repeats_interrupted_calls_until_success() {
        let mut calls = 0;
        let result = retry_interrupted(|| {
            calls += 1;
            if calls <= INTERRUPTS_BEFORE_OK {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(calls, INTERRUPTS_BEFORE_OK + 1);
    }

    #[test]
    fn retry_returns_other_errors_at_once() {
        let mut calls = 0;
        let error = retry_interrupted(|| {
            calls += 1;
            Err(io::Error::from_raw_os_error(EIO))
        })
        .expect_err("other OS error stops retries");
        assert_eq!(calls, 1);
        assert_eq!(error.raw_os_error(), Some(EIO));
        assert_eq!(error.kind(), io::Error::from_raw_os_error(EIO).kind());
    }

    #[test]
    fn retry_returns_a_later_other_error_after_interrupted() {
        let mut calls = 0;
        let error = retry_interrupted(|| {
            calls += 1;
            if calls <= INTERRUPTS_BEFORE_ERR {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            Err(io::Error::from_raw_os_error(EIO))
        })
        .expect_err("later OS error stops retries");
        assert_eq!(calls, INTERRUPTS_BEFORE_ERR + 1);
        assert_eq!(error.raw_os_error(), Some(EIO));
        assert_eq!(error.kind(), io::Error::from_raw_os_error(EIO).kind());
    }
}
