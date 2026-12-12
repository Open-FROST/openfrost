//! Hardened Unix filesystem primitives (`0700`/`0600`, `O_NOFOLLOW | O_NONBLOCK`, ownership, xattr).

use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

/// Returns the calling process's effective Unix user ID.
#[cfg(unix)]
pub(crate) fn current_uid() -> u32 {
    // SAFETY: `geteuid(2)` takes no arguments, has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// Returns `(st_dev, st_ino)` for `meta`.
#[cfg(unix)]
pub(crate) fn metadata_dev_ino(meta: &Metadata) -> (u64, u64) {
    (meta.dev(), meta.ino())
}

/// Creates a new directory with mode `0o700`.
#[cfg(unix)]
pub(crate) fn create_dir_0700(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(path)
}

fn ensure_owned_dir(meta: &Metadata) -> io::Result<(u64, u64)> {
    #[cfg(unix)]
    {
        if !meta.file_type().is_dir() {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        if meta.uid() != current_uid() {
            return Err(io::Error::from(ErrorKind::PermissionDenied));
        }
        Ok(metadata_dev_ino(meta))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        Err(io::Error::from(ErrorKind::Unsupported))
    }
}

fn ensure_owned_single_file(meta: &Metadata) -> io::Result<(u64, u64)> {
    #[cfg(unix)]
    {
        if !meta.file_type().is_file() || meta.nlink() != 1 {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        if meta.uid() != current_uid() {
            return Err(io::Error::from(ErrorKind::PermissionDenied));
        }
        Ok(metadata_dev_ino(meta))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        Err(io::Error::from(ErrorKind::Unsupported))
    }
}

/// Opens an existing directory with `O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK`, checking owner and `(dev, ino)`.
#[cfg(unix)]
pub(crate) fn open_dir_hardened(path: &Path) -> io::Result<(File, (u64, u64))> {
    let lmeta = fs::symlink_metadata(path)?;
    let expected = ensure_owned_dir(&lmeta)?;
    let flags = libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)?;
    let actual = ensure_owned_dir(&file.metadata()?)?;
    if actual != expected {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    Ok((file, actual))
}

/// Verifies that `path`, if present, is a regular single-link file owned by the current UID.
#[cfg(unix)]
pub(crate) fn check_regular_single_link(path: &Path) -> io::Result<Option<(u64, u64)>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    ensure_owned_single_file(&meta).map(Some)
}

/// Opens an existing regular single-link file for reading with `O_NOFOLLOW | O_NONBLOCK`.
#[cfg(unix)]
pub(crate) fn open_file_read_hardened(path: &Path) -> io::Result<File> {
    let expected = ensure_owned_single_file(&fs::symlink_metadata(path)?)?;
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)?;
    let actual = ensure_owned_single_file(&file.metadata()?)?;
    if actual != expected {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    Ok(file)
}

/// Creates a brand-new mode `0o600` regular file with `create_new(true)` and `O_NOFOLLOW | O_NONBLOCK`.
#[cfg(unix)]
pub(crate) fn create_file_0600_new(path: &Path) -> io::Result<File> {
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(flags)
        .open(path)?;
    ensure_owned_single_file(&file.metadata()?)?;
    Ok(file)
}

/// Opens an existing regular single-link file for in-place zero-wiping with `O_NOFOLLOW | O_NONBLOCK`.
#[cfg(unix)]
pub(crate) fn open_file_write_hardened(path: &Path) -> io::Result<(File, u64)> {
    let expected = ensure_owned_single_file(&fs::symlink_metadata(path)?)?;
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = OpenOptions::new()
        .write(true)
        .custom_flags(flags)
        .open(path)?;
    let fmeta = file.metadata()?;
    let actual = ensure_owned_single_file(&fmeta)?;
    if actual != expected {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    Ok((file, fmeta.len()))
}

/// Sets macOS's sticky Time Machine backup exclusion extended attribute on an open directory FD.
#[cfg(target_os = "macos")]
pub(crate) fn exclude_from_time_machine_fd(dir: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    const NAME: &std::ffi::CStr = c"com.apple.metadata:com_apple_backup_excludeItem";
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
            0,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// No-op on non-macOS targets where Time Machine does not exist.
#[cfg(not(target_os = "macos"))]
pub(crate) fn exclude_from_time_machine_fd(_dir: &File) -> io::Result<()> {
    Ok(())
}

/// Reads the Time Machine exclusion extended attribute from an open directory FD in macOS tests.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn read_time_machine_xattr(dir: &File) -> io::Result<Vec<u8>> {
    use std::os::fd::AsRawFd;
    const NAME: &std::ffi::CStr = c"com.apple.metadata:com_apple_backup_excludeItem";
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
