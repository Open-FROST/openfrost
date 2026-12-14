//! macOS Time Machine exclusion through `fsetxattr`, `fgetxattr` and `fremovexattr` on a locked
//! directory descriptor. Other systems keep no exclusion.

use std::fs::File;
use std::io;

#[cfg(target_os = "macos")]
use std::os::fd::AsRawFd;

/// The extended attribute that excludes an item from macOS Time Machine backups.
#[cfg(target_os = "macos")]
const TIME_MACHINE_EXCLUSION: &std::ffi::CStr = c"com.apple.metadata:com_apple_backup_excludeItem";

/// Sets macOS's sticky Time Machine backup exclusion extended attribute on an open directory FD.
/// Returns whether the attribute is new. An attribute that exists gets the sticky value too.
#[cfg(target_os = "macos")]
pub(crate) fn exclude_from_time_machine_fd(dir: &File) -> io::Result<bool> {
    match set_time_machine_exclusion(dir, libc::XATTR_CREATE) {
        Ok(()) => Ok(true),
        Err(err) if err.raw_os_error() == Some(libc::EEXIST) => {
            set_time_machine_exclusion(dir, 0).map(|()| false)
        }
        Err(err) => Err(err),
    }
}

/// Writes the sticky exclusion value with the `fsetxattr` `options`. Each write has its own
/// fault point, so a test can fail the update of an attribute that exists.
#[cfg(target_os = "macos")]
fn set_time_machine_exclusion(dir: &File, options: libc::c_int) -> io::Result<()> {
    crate::fault::point("setxattr")?;
    const NAME: &std::ffi::CStr = TIME_MACHINE_EXCLUSION;
    const VALUE: &[u8] = b"bplist00_\x10\x11com.apple.backupd\x08\
        \0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x1c";
    // SAFETY: `dir.as_raw_fd()` is an open directory descriptor, `NAME` is NUL-terminated and
    // `VALUE` is readable for `VALUE.len()` bytes.
    let rc = unsafe {
        libc::fsetxattr(
            dir.as_raw_fd(),
            NAME.as_ptr(),
            VALUE.as_ptr().cast(),
            VALUE.len(),
            0,
            options,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Numbers the call on non-macOS targets where Time Machine does not exist. Reports a new
/// attribute, so that undo numbers the same calls as on macOS.
#[cfg(not(target_os = "macos"))]
pub(crate) fn exclude_from_time_machine_fd(_dir: &File) -> io::Result<bool> {
    crate::fault::point("setxattr").map(|()| true)
}

/// Reports whether an open directory FD carries the Time Machine exclusion attribute in tests. A
/// failed query other than a missing attribute returns an error.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn has_time_machine_exclusion_fd(dir: &File) -> io::Result<bool> {
    crate::fault::point("getxattr")?;
    // SAFETY: `dir.as_raw_fd()` is an open descriptor and the name is NUL-terminated. A null
    // buffer of size 0 asks only for the attribute's length, so nothing is written.
    let len = unsafe {
        libc::fgetxattr(
            dir.as_raw_fd(),
            TIME_MACHINE_EXCLUSION.as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    let err = io::Error::last_os_error();
    match len {
        0.. => Ok(true),
        _ if err.raw_os_error() == Some(libc::ENOATTR) => Ok(false),
        _ => Err(err),
    }
}

/// Reports `false` in tests on non-macOS targets where Time Machine does not exist.
#[cfg(all(test, not(target_os = "macos")))]
pub(crate) fn has_time_machine_exclusion_fd(_dir: &File) -> io::Result<bool> {
    crate::fault::point("getxattr").map(|()| false)
}

/// Removes the Time Machine exclusion attribute from an open directory FD, if present.
#[cfg(target_os = "macos")]
pub(crate) fn remove_time_machine_exclusion_fd(dir: &File) -> io::Result<()> {
    crate::fault::point("removexattr")?;
    // SAFETY: `dir.as_raw_fd()` is an open descriptor and the name is NUL-terminated.
    let rc = unsafe { libc::fremovexattr(dir.as_raw_fd(), TIME_MACHINE_EXCLUSION.as_ptr(), 0) };
    let err = io::Error::last_os_error();
    match rc {
        0 => Ok(()),
        _ if err.raw_os_error() == Some(libc::ENOATTR) => Ok(()),
        _ => Err(err),
    }
}

/// No-op on non-macOS targets where Time Machine does not exist.
#[cfg(not(target_os = "macos"))]
pub(crate) fn remove_time_machine_exclusion_fd(_dir: &File) -> io::Result<()> {
    crate::fault::point("removexattr")
}

/// Reads the Time Machine exclusion extended attribute from an open directory FD in macOS tests.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn read_time_machine_xattr(dir: &File) -> io::Result<Vec<u8>> {
    const NAME: &std::ffi::CStr = TIME_MACHINE_EXCLUSION;
    let mut buf = vec![0u8; 256];
    // SAFETY: `dir.as_raw_fd()` is an open descriptor, `NAME` is NUL-terminated and `buf` holds
    // `buf.len()` writable bytes.
    let len = unsafe {
        libc::fgetxattr(
            dir.as_raw_fd(),
            NAME.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            0,
        )
    };
    if len < 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(usize::try_from(len).unwrap_or(0));
    Ok(buf)
}
