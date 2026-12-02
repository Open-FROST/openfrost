//! This module reads the board the signer runs on, and the [`Binding`] that ties the signer's
//! state to that board. The binding is the board's serial number, so another Pi can't open a copy
//! of the SD card.

use signer_core::storage::Binding;
use std::io;
use std::path::{Path, PathBuf};

/// Raspberry Pi firmware puts the serial number in the device tree, as a NUL-terminated string,
/// and in `/proc/cpuinfo`, on its `Serial` line.
const DEVICE_TREE_SERIAL: &str = "/proc/device-tree/serial-number";
const CPUINFO: &str = "/proc/cpuinfo";

/// A `Board` has a serial number, unique to the board.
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
    /// `at` reads the serial number from the given files in place of the system's files. Tests use
    /// this constructor.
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
    /// `serial` reads the serial from the device tree, or else from `/proc/cpuinfo`. A serial that
    /// is missing, blank or all zeros (as on boards without one) is an error, because a binding to
    /// it wouldn't tie the state to any one board.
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

/// `cpuinfo_serial` returns the value of the `Serial` line in `/proc/cpuinfo`.
fn cpuinfo_serial(cpuinfo: &str) -> Option<&str> {
    cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "Serial").then(|| value.trim())
    })
}

/// `real_serial` returns the serial in lowercase, if it is a real one, made of hex digits and not
/// all zeros.
fn real_serial(serial: &str) -> Option<String> {
    let serial = serial.trim().to_lowercase();
    let hex = !serial.is_empty() && serial.chars().all(|c| c.is_ascii_hexdigit());
    (hex && serial.chars().any(|c| c != '0')).then_some(serial)
}
