//! This module overwrites secret byte slices with zero, using volatile writes and a compiler
//! fence.

use core::ptr;
use core::sync::atomic::{compiler_fence, Ordering};

/// `wipe` overwrites every byte of `bytes` with zero.
///
/// Each byte is written with [`core::ptr::write_volatile`], followed by a
/// [`core::sync::atomic::compiler_fence`] with [`Ordering::SeqCst`], so the compiler keeps the
/// writes even when `bytes` is about to be dropped or never read again.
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
