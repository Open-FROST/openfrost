//! This module reads the board the signer runs on, and the [`Binding`] its state is sealed to.
//! The binding is the board's serial number, so an SD card copied into another Pi won't open
//! there.

use signer_core::storage::Binding;
use std::io;
use std::path::{Path, PathBuf};

/// Where Raspberry Pi firmware puts the serial number: the device tree, as a NUL-terminated
/// string, and `/proc/cpuinfo`, on its `Serial` line.
const DEVICE_TREE_SERIAL: &str = "/proc/device-tree/serial-number";
const CPUINFO: &str = "/proc/cpuinfo";

/// Something with a serial number, unique to the board.
pub trait Board {
    /// `serial` gives the board's serial number.
    fn serial(&self) -> io::Result<String>;
}

/// `binding` gives the [`Binding`] for `board`'s state, which is its serial number in lowercase
/// hex.
pub fn binding(board: &impl Board) -> io::Result<Binding> {
    Ok(Binding::new(board.serial()?.to_lowercase().into_bytes()))
}

/// `RaspberryPi` reads a Raspberry Pi's serial number from the device tree, or else from
/// `/proc/cpuinfo`.
pub struct RaspberryPi {
    device_tree: PathBuf,
    cpuinfo: PathBuf,
}

impl RaspberryPi {
    /// `at` reads the serial number from the given files in place of the system's. Tests use it.
    pub fn at(device_tree: &Path, cpuinfo: &Path) -> Self {
        RaspberryPi {
            device_tree: device_tree.into(),
            cpuinfo: cpuinfo.into(),
        }
    }
}

impl Default for RaspberryPi {
    fn default() -> Self {
        RaspberryPi::at(Path::new(DEVICE_TREE_SERIAL), Path::new(CPUINFO))
    }
}

impl Board for RaspberryPi {
    /// The serial from the device tree, or else from `/proc/cpuinfo`. One that is missing, blank
    /// or all zeros (as on boards without one) is an error: it would bind nothing.
    fn serial(&self) -> io::Result<String> {
        let from_tree = || {
            let bytes = std::fs::read(&self.device_tree).ok()?;
            real_serial(String::from_utf8_lossy(&bytes).trim_end_matches('\0'))
        };
        let from_cpuinfo = || {
            let cpuinfo = std::fs::read_to_string(&self.cpuinfo).ok()?;
            real_serial(cpuinfo_serial(&cpuinfo)?)
        };
        from_tree()
            .or_else(from_cpuinfo)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no board serial number"))
    }
}

/// The value of the `Serial` line in `/proc/cpuinfo`.
fn cpuinfo_serial(cpuinfo: &str) -> Option<&str> {
    cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "Serial").then(|| value.trim())
    })
}

/// The serial in lowercase, if it is one: hex digits, not all zeros.
fn real_serial(serial: &str) -> Option<String> {
    let serial = serial.trim().to_lowercase();
    let hex = !serial.is_empty() && serial.chars().all(|c| c.is_ascii_hexdigit());
    (hex && serial.chars().any(|c| c != '0')).then_some(serial)
}
