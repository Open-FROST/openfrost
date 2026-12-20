//! Resolve tty links under sysfs. Each port can disappear between any two reads.

use super::fields::sysfs::{attribute, tty_name, usb_id, HEX_DIGITS};
use super::{Error, PortInfo, MAX_ENTRIES, MAX_PARENTS, MAX_TEXT};
use std::ffi::CStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub(super) fn list(sys: &Path) -> Result<Vec<PortInfo>, Error> {
    let root = fs::canonicalize(sys).map_err(Error::Io)?;
    let entries = fs::read_dir(root.join("class/tty")).map_err(Error::Io)?;
    scan(&root, entries)
}

pub(super) fn scan(
    root: &Path,
    entries: impl Iterator<Item = io::Result<fs::DirEntry>>,
) -> Result<Vec<PortInfo>, Error> {
    let mut ports = Vec::new();
    for (i, entry) in entries.enumerate() {
        if i >= MAX_ENTRIES {
            return Err(Error::ScanLimit);
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if vanished(&error) => continue,
            Err(error) => return Err(Error::Io(error)),
        };
        let name = entry.file_name();
        let Some(tty) = name.to_str().and_then(tty_name) else {
            continue;
        };
        if let Some(port) = inspect(root, &entry.path(), tty) {
            ports.push(port);
        }
    }
    Ok(ports)
}

fn vanished(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::ENOENT | libc::ENODEV | libc::ENXIO | libc::ESTALE | libc::EIO)
    )
}

fn inspect(root: &Path, tty_entry: &Path, tty: &str) -> Option<PortInfo> {
    let link = tty_entry.join("device");
    let device = fs::canonicalize(&link).ok()?;
    if !device.starts_with(root) {
        return None;
    }
    let original = File::open(&device).ok()?;
    let info = describe(root, &device, tty)?;
    // A reconnect can reuse both the tty name and its path during the scan.
    let before = original.metadata().ok()?;
    let after = fs::metadata(&link).ok()?;
    if (before.dev(), before.ino()) != (after.dev(), after.ino()) {
        return None;
    }
    Some(info)
}

fn usb_device<'a>(root: &Path, device: &'a Path) -> Option<&'a Path> {
    let usb = root.join("bus/usb");
    let mut ancestors = device.ancestors().take(MAX_PARENTS);
    while let Some(node) = ancestors.next() {
        if node == root || !node.starts_with(root) {
            return None;
        }
        // A missing subsystem link can mean unplug. Never search past a missing node.
        if fs::canonicalize(node.join("subsystem")).ok()? != usb {
            continue;
        }
        // Only the immediate parent of a USB interface can supply its device ids.
        if node.join("bInterfaceNumber").try_exists().ok()? {
            let parent = ancestors.next()?;
            return (parent != root && fs::canonicalize(parent.join("subsystem")).ok()? == usb)
                .then_some(parent);
        }
        return Some(node);
    }
    None
}

pub(super) fn describe(root: &Path, device: &Path, tty: &str) -> Option<PortInfo> {
    // Anchor all attribute reads to one directory even if the path is reused.
    let usb = File::open(usb_device(root, device)?).ok()?;
    Some(PortInfo {
        path: Path::new("/dev").join(tty),
        vendor_id: usb_id(&read(&usb, c"idVendor", HEX_DIGITS)?)?,
        product_id: usb_id(&read(&usb, c"idProduct", HEX_DIGITS)?)?,
        serial_number: read(&usb, c"serial", MAX_TEXT),
        product_name: read(&usb, c"product", MAX_TEXT),
    })
}

fn read(dir: &File, field: &CStr, limit: usize) -> Option<String> {
    let flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW;
    // SAFETY: dir is live, field is terminated and the flags require no mode argument.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), field.as_ptr(), flags) };
    if fd < 0 {
        return None;
    }
    // SAFETY: openat returned a fresh descriptor, now solely owned by file.
    let file = unsafe { File::from_raw_fd(fd) };
    // Allow one newline and one extra byte to distinguish truncation from an exact fit.
    let mut raw = Vec::new();
    file.take((limit + 2) as u64).read_to_end(&mut raw).ok()?;
    attribute(&raw, limit).map(str::to_owned)
}
