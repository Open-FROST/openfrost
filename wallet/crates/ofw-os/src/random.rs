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
/// A failed call returns the OS's error. `buf` may then hold some random bytes and some of its old
/// contents, so its contents must not be used.
pub fn random_bytes(buf: &mut [u8]) -> io::Result<()> {
    for chunk in buf.chunks_mut(GETENTROPY_MAX) {
        // SAFETY: `chunk` is valid for writes of `chunk.len()` bytes for the whole call, and
        // `chunk.len()` is at most 256, the most `getentropy` accepts. `getentropy` writes only
        // within those bytes, and keeps no pointer after it returns.
        let status = unsafe { getentropy(chunk.as_mut_ptr().cast(), chunk.len()) };
        if status != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
