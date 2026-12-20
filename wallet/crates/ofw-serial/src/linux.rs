//! Resolve tty links under sysfs. Each port can disappear between any two reads.

use super::{text, Error, PortInfo, MAX_ENTRIES, MAX_PARENTS, MAX_TEXT};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

const HEX_DIGITS: usize = 4;
const MAX_INDEX_DIGITS: usize = 10;

pub(super) fn list(sys: &Path) -> Result<Vec<PortInfo>, Error> {
    let root = fs::canonicalize(sys).map_err(Error::Io)?;
    let entries = fs::read_dir(root.join("class/tty")).map_err(Error::Io)?;
    let mut ports = Vec::new();
    for (i, entry) in entries.enumerate() {
        if i >= MAX_ENTRIES {
            return Err(Error::ScanLimit);
        }
        let entry = entry.map_err(Error::Io)?;
        let name = entry.file_name();
        let Some(tty) = name.to_str().and_then(tty_name) else {
            continue;
        };
        if let Some(port) = inspect(&root, &entry.path(), tty) {
            ports.push(port);
        }
    }
    Ok(ports)
}

pub(super) fn tty_name(name: &str) -> Option<&str> {
    let index = name
        .strip_prefix("ttyACM")
        .or_else(|| name.strip_prefix("ttyUSB"))?;
    if !(1..=MAX_INDEX_DIGITS).contains(&index.len()) || !index.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(name)
}

fn inspect(root: &Path, tty_entry: &Path, tty: &str) -> Option<PortInfo> {
    let device = fs::canonicalize(tty_entry.join("device")).ok()?;
    for parent in device.ancestors().take(MAX_PARENTS) {
        if parent == root || !parent.starts_with(root) {
            break;
        }
        // Stop at the device, even when one attribute vanished. A hub also has USB ids.
        if parent.join("idVendor").try_exists().ok()?
            || parent.join("idProduct").try_exists().ok()?
            || parent.join("busnum").try_exists().ok()?
        {
            return Some(PortInfo {
                path: Path::new("/dev").join(tty),
                vendor_id: usb_id(&read(parent, "idVendor", HEX_DIGITS)?)?,
                product_id: usb_id(&read(parent, "idProduct", HEX_DIGITS)?)?,
                serial_number: read(parent, "serial", MAX_TEXT),
                product_name: read(parent, "product", MAX_TEXT),
            });
        }
    }
    None
}

fn read(dir: &Path, field: &str, limit: usize) -> Option<String> {
    // Allow one newline and one extra byte to distinguish truncation from an exact fit.
    let mut raw = Vec::new();
    File::open(dir.join(field))
        .ok()?
        .take((limit + 2) as u64)
        .read_to_end(&mut raw)
        .ok()?;
    attribute(&raw, limit).map(str::to_owned)
}

pub(super) fn attribute(bytes: &[u8], limit: usize) -> Option<&str> {
    let raw = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    if raw.len() > limit {
        return None;
    }
    text(std::str::from_utf8(raw).ok()?)
}

pub(super) fn usb_id(value: &str) -> Option<u16> {
    if value.len() != HEX_DIGITS || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(value, 16).ok()
}
