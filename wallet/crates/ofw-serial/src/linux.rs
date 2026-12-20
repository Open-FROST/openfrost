//! Resolve tty links under sysfs. Each port can disappear between any two reads.

use super::fields::sysfs::{attribute, tty_name, usb_id, HEX_DIGITS};
use super::{Error, PortInfo, MAX_ENTRIES, MAX_PARENTS, MAX_TEXT};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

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
