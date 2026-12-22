//! USB serial ports for the desktop wallet. The caller supplies framing and protocol checks.
//!
//! Linux requires the existing N_TTY line discipline. A CDC-ACM device can
//! receive echoes during setup despite the local `TCOOFF` request. Flushing
//! cannot recall bytes already sent. The kernel can also write saved echoes
//! after open for input a previous opener consumed with ECHO on. A failed
//! setup can release output that a previous opener stopped. Framing must
//! tolerate leading noise. Frostsnap finds its magic bytes to resynchronize.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

use std::path::PathBuf;

/// A snapshot of a USB serial interface. USB descriptors are untrusted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortInfo {
    /// The local callout device node.
    pub path: PathBuf,
    /// The USB device's vendor identifier.
    pub vendor_id: u16,
    /// The product identifier assigned by that vendor.
    pub product_id: u16,
    /// A device-supplied serial number, when available.
    pub serial_number: Option<String>,
    /// A device-supplied product label, when available.
    pub product_name: Option<String>,
}

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(any(target_os = "macos", test))]
mod properties;

#[cfg(test)]
mod discovery_tests;

mod error;
mod fields;

/// Access to the same string parsers on both hosts for the separate fuzz workspace.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing {
    pub use super::fields::{
        callout,
        sysfs::{attribute, tty_name, usb_id},
    };
}

mod port;
mod signer;
pub use error::Error;
pub use port::{open, Port};
pub use signer::list_signer_ports;

#[cfg(target_os = "macos")]
mod mac;

const MAX_TEXT: usize = 255;
const MAX_ENTRIES: usize = 4096;
const MAX_PARENTS: usize = 32;

fn text(value: &str) -> Option<&str> {
    if value.is_empty() || value.len() > MAX_TEXT || value.chars().any(char::is_control) {
        return None;
    }
    Some(value)
}

/// Lists USB callout devices with a valid pair of USB identifiers, ordered by path.
///
/// Devices can disappear during enumeration. An incomplete entry is skipped.
/// Missing or malformed optional descriptions appear as `None`. Directory read errors
/// and registry lookup failures end the scan. An absent parent ends only its own walk.
pub fn list_ports() -> Result<Vec<PortInfo>, Error> {
    #[cfg(target_os = "linux")]
    let mut ports = linux::list(std::path::Path::new("/sys"))?;
    #[cfg(target_os = "macos")]
    let mut ports = mac::list()?;
    ports.sort_by(|a, b| a.path.cmp(&b.path));
    ports.dedup_by(|a, b| a.path == b.path);
    Ok(ports)
}
