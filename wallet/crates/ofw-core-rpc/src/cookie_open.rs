//! This module opens `.cookie` files without following symlinks or blocking on FIFOs.

use std::fs::{File, OpenOptions};
use std::path::Path;

use crate::CoreRpcError;

/// This opens a `.cookie` file with `O_NOFOLLOW | O_NONBLOCK` on macOS and Linux.
pub(crate) fn open_cookie_file(path: &Path) -> Result<File, CoreRpcError> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    apply_cookie_open_flags(&mut opts);
    opts.open(path).map_err(|_| CoreRpcError::InvalidCookie)
}

/// This sets `O_NOFOLLOW | O_NONBLOCK` on macOS.
#[cfg(target_os = "macos")]
fn apply_cookie_open_flags(opts: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    const O_NONBLOCK: i32 = 0x0004;
    const O_NOFOLLOW: i32 = 0x0100;
    opts.custom_flags(O_NONBLOCK | O_NOFOLLOW);
}

/// This sets `O_NOFOLLOW | O_NONBLOCK` on Linux targets where `O_NOFOLLOW` is `0x20000`.
#[cfg(all(
    target_os = "linux",
    any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "riscv64",
        target_arch = "s390x",
        target_arch = "loongarch64"
    )
))]
fn apply_cookie_open_flags(opts: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    const O_NONBLOCK: i32 = 0x0800;
    const O_NOFOLLOW: i32 = 0x20000;
    opts.custom_flags(O_NONBLOCK | O_NOFOLLOW);
}

/// This sets `O_NOFOLLOW | O_NONBLOCK` on Linux targets where `O_NOFOLLOW` is `0x8000`.
#[cfg(all(
    target_os = "linux",
    any(
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "powerpc",
        target_arch = "powerpc64"
    )
))]
fn apply_cookie_open_flags(opts: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    const O_NONBLOCK: i32 = 0x0800;
    const O_NOFOLLOW: i32 = 0x8000;
    opts.custom_flags(O_NONBLOCK | O_NOFOLLOW);
}

/// Other targets rely on `symlink_metadata` before `open` and `fstat` after `open`.
#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "riscv64",
            target_arch = "s390x",
            target_arch = "loongarch64",
            target_arch = "aarch64",
            target_arch = "arm",
            target_arch = "powerpc",
            target_arch = "powerpc64"
        )
    )
)))]
fn apply_cookie_open_flags(_opts: &mut OpenOptions) {}
