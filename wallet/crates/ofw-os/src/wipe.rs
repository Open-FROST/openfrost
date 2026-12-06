//! This module overwrites secret byte slices with zero, using volatile writes and a compiler
//! fence.

use core::ptr;
use core::sync::atomic::{compiler_fence, Ordering};

/// `wipe` overwrites every byte of `bytes` with zero.
///
/// `wipe` writes each byte with [`core::ptr::write_volatile`], then runs
/// [`core::sync::atomic::compiler_fence`] with [`Ordering::SeqCst`]. The volatile writes and fence
/// keep the zeroing even when nothing reads `bytes` before drop.
pub fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: `byte` comes from the exclusive slice `bytes`, so its pointer is valid and
        // aligned for writing one byte, and writing zero leaves that byte initialized.
        unsafe {
            ptr::write_volatile(byte, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}
