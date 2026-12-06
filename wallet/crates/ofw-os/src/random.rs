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
    fill_chunks(buf, fill_chunk)
}

/// `fill_chunks` splits `buf` into chunks of at most `GETENTROPY_MAX` bytes and retries `fill` on
/// interrupted calls.
fn fill_chunks(
    buf: &mut [u8],
    mut fill: impl FnMut(&mut [u8]) -> io::Result<()>,
) -> io::Result<()> {
    for chunk in buf.chunks_mut(GETENTROPY_MAX) {
        retry_interrupted(|| fill(chunk))?;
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

/// `fill_chunk` fills `chunk` through one `getentropy(2)` call. An empty `chunk` needs no call.
fn fill_chunk(chunk: &mut [u8]) -> io::Result<()> {
    if chunk.is_empty() {
        return Ok(());
    }
    // SAFETY: `chunk` is non-empty and valid for writes of `chunk.len()` bytes for the whole call.
    // A chunk longer than `GETENTROPY_MAX` makes `getentropy` fail without writing, with `EIO` on
    // glibc and musl and `EINVAL` on macOS. `getentropy` writes only within `chunk` and keeps no
    // pointer after the call returns.
    let status = unsafe { getentropy(chunk.as_mut_ptr().cast(), chunk.len()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{fill_chunk, fill_chunks, retry_interrupted, GETENTROPY_MAX};

    /// `EINTR` is 4 on both macOS and Linux.
    const EINTR: i32 = 4;

    /// `EIO` is 5 on both macOS and Linux.
    const EIO: i32 = 5;

    /// `EAGAIN` is 35 on macOS and 11 on Linux.
    #[cfg(target_os = "macos")]
    const EAGAIN: i32 = 35;

    /// `EAGAIN` is 35 on macOS and 11 on Linux.
    #[cfg(target_os = "linux")]
    const EAGAIN: i32 = 11;

    /// This test fails twice with `EINTR` before the third call succeeds.
    const INTERRUPTS_BEFORE_OK: usize = 2;

    /// This test fails once with `EINTR` before the second call returns another error.
    const INTERRUPTS_BEFORE_ERR: usize = 1;

    /// A non-interrupted error stops on the first call.
    const MAX_IMMEDIATE_ERR_CALLS: usize = 1;

    /// One byte past `GETENTROPY_MAX` makes `getentropy` return an error.
    const OVERSIZED_CHUNK_LEN: usize = GETENTROPY_MAX + 1;

    /// A non-zero sentinel byte detects any write to a rejected buffer.
    const UNCHANGED_SENTINEL: u8 = 0xA5;

    // Two full chunks and a shorter tail exercise chunking past `GETENTROPY_MAX`.
    const FULL_CHUNKS: usize = 2;
    const TAIL_LEN: usize = 19;
    const MULTI_CHUNK_LEN: usize = GETENTROPY_MAX * FULL_CHUNKS + TAIL_LEN;
    const TOTAL_CHUNKS: usize = FULL_CHUNKS + 1;

    /// Each chunk fails once with `EINTR` before its second attempt fills the slice.
    const INTERRUPTS_PER_CHUNK: usize = 1;

    /// One chunk succeeds before the next chunk fails with `EINTR` and then `EIO`.
    const SUCCEEDING_CHUNKS_BEFORE_ERR: usize = 1;

    /// Distinct non-zero marker bytes confirm that `fill_chunks` fills each chunk in order.
    const CHUNK_FILLS: [u8; TOTAL_CHUNKS] = [0x11, 0x22, 0x33];

    /// `assert_retry_stops` checks that `retry_interrupted` returns `os_error` on the first call.
    fn assert_retry_stops(os_error: i32) -> io::Error {
        let max_calls = MAX_IMMEDIATE_ERR_CALLS;
        let mut calls = 0;
        let error = retry_interrupted(|| {
            calls += 1;
            assert!(
                calls <= max_calls,
                "retry_interrupted exceeded {max_calls} allowed call"
            );
            Err(io::Error::from_raw_os_error(os_error))
        })
        .expect_err("non-interrupted OS error stops retries");
        assert_eq!(calls, max_calls);
        assert_eq!(error.raw_os_error(), Some(os_error));
        error
    }

    #[test]
    fn retry_repeats_interrupted_calls_until_success() {
        let max_calls = INTERRUPTS_BEFORE_OK + 1;
        let mut calls = 0;
        let result = retry_interrupted(|| {
            calls += 1;
            assert!(
                calls <= max_calls,
                "retry_interrupted exceeded {max_calls} allowed calls"
            );
            if calls <= INTERRUPTS_BEFORE_OK {
                return Err(io::Error::from_raw_os_error(EINTR));
            }
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(calls, max_calls);
    }

    #[test]
    fn retry_returns_other_errors_at_once() {
        let error = assert_retry_stops(EIO);
        assert_eq!(error.kind(), io::Error::from_raw_os_error(EIO).kind());
    }

    #[test]
    fn retry_returns_would_block_at_once() {
        let error = assert_retry_stops(EAGAIN);
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn retry_returns_a_later_other_error_after_interrupted() {
        let max_calls = INTERRUPTS_BEFORE_ERR + 1;
        let mut calls = 0;
        let error = retry_interrupted(|| {
            calls += 1;
            assert!(
                calls <= max_calls,
                "retry_interrupted exceeded {max_calls} allowed calls"
            );
            if calls <= INTERRUPTS_BEFORE_ERR {
                return Err(io::Error::from_raw_os_error(EINTR));
            }
            Err(io::Error::from_raw_os_error(EIO))
        })
        .expect_err("later OS error stops retries");
        assert_eq!(calls, max_calls);
        assert_eq!(error.raw_os_error(), Some(EIO));
        assert_eq!(error.kind(), io::Error::from_raw_os_error(EIO).kind());
    }

    /// `assert_chunk_fits` checks that `fill_chunks` passes a non-empty chunk within
    /// `GETENTROPY_MAX`.
    fn assert_chunk_fits(chunk: &[u8]) {
        assert!(!chunk.is_empty(), "fill_chunks passed an empty chunk");
        assert!(
            chunk.len() <= GETENTROPY_MAX,
            "chunk length {} exceeded {GETENTROPY_MAX} bytes",
            chunk.len()
        );
    }

    #[test]
    fn fill_chunks_fills_each_chunk_with_one_call() {
        let mut buf = [0u8; MULTI_CHUNK_LEN];
        let mut calls = 0;
        let result = fill_chunks(&mut buf, |chunk| {
            calls += 1;
            assert!(
                calls <= TOTAL_CHUNKS,
                "fill_chunks exceeded {TOTAL_CHUNKS} allowed calls"
            );
            assert_chunk_fits(chunk);
            chunk.fill(CHUNK_FILLS[calls - 1]);
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(calls, TOTAL_CHUNKS);
        for (chunk, &fill) in buf.chunks(GETENTROPY_MAX).zip(&CHUNK_FILLS) {
            assert!(chunk.iter().all(|&byte| byte == fill));
        }
    }

    #[test]
    fn fill_chunks_retries_interrupted_calls_and_fills_every_chunk() {
        let max_calls = TOTAL_CHUNKS * (INTERRUPTS_PER_CHUNK + 1);
        let mut buf = [0u8; MULTI_CHUNK_LEN];
        let mut calls = 0;
        let mut chunk_index = 0;
        let mut chunk_attempts = 0;
        let result = fill_chunks(&mut buf, |chunk| {
            calls += 1;
            assert!(
                calls <= max_calls,
                "fill_chunks exceeded {max_calls} allowed calls"
            );
            assert_chunk_fits(chunk);
            chunk_attempts += 1;
            if chunk_attempts <= INTERRUPTS_PER_CHUNK {
                return Err(io::Error::from_raw_os_error(EINTR));
            }
            chunk.fill(CHUNK_FILLS[chunk_index]);
            chunk_index += 1;
            chunk_attempts = 0;
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(calls, max_calls);
        assert_eq!(chunk_index, TOTAL_CHUNKS);
        for (chunk, &fill) in buf.chunks(GETENTROPY_MAX).zip(&CHUNK_FILLS) {
            assert!(chunk.iter().all(|&byte| byte == fill));
        }
    }

    #[test]
    fn fill_chunks_returns_other_error_after_interrupted() {
        let max_calls = SUCCEEDING_CHUNKS_BEFORE_ERR + INTERRUPTS_BEFORE_ERR + 1;
        let mut buf = [0u8; MULTI_CHUNK_LEN];
        let mut calls = 0;
        let error = fill_chunks(&mut buf, |chunk| {
            calls += 1;
            assert!(
                calls <= max_calls,
                "fill_chunks exceeded {max_calls} allowed calls"
            );
            assert_chunk_fits(chunk);
            if calls <= SUCCEEDING_CHUNKS_BEFORE_ERR {
                chunk.fill(CHUNK_FILLS[0]);
                return Ok(());
            }
            if calls <= SUCCEEDING_CHUNKS_BEFORE_ERR + INTERRUPTS_BEFORE_ERR {
                return Err(io::Error::from_raw_os_error(EINTR));
            }
            Err(io::Error::from_raw_os_error(EIO))
        })
        .expect_err("other OS error stops fill_chunks");
        assert_eq!(calls, max_calls);
        assert_eq!(error.raw_os_error(), Some(EIO));
        assert_eq!(error.kind(), io::Error::from_raw_os_error(EIO).kind());
    }

    #[test]
    fn fill_chunks_skips_the_filler_for_an_empty_buffer() {
        let result = fill_chunks(&mut [], |_| {
            panic!("fill_chunks called the filler for an empty buffer");
        });
        assert!(result.is_ok());
    }

    #[test]
    fn fill_chunk_accepts_an_empty_slice() {
        assert!(fill_chunk(&mut []).is_ok());
    }

    #[test]
    fn fill_chunk_rejects_an_oversized_slice_without_writing() {
        let mut buf = [UNCHANGED_SENTINEL; OVERSIZED_CHUNK_LEN];
        let error = fill_chunk(&mut buf).expect_err("oversized chunk makes getentropy fail");
        assert!(error.raw_os_error().is_some());
        assert_eq!(buf, [UNCHANGED_SENTINEL; OVERSIZED_CHUNK_LEN]);
    }
}
