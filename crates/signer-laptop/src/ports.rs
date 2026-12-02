//! This module handles the laptop's serial ports. It lists them for the user to pick from, opens
//! the link over one at the app's line settings, and remembers the port each signer used last.

use serialport::{DataBits, FlowControl, Parity, SerialPortInfo, SerialPortType, StopBits};
use signer_core::transport::Transport;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// This is how long a write may wait for the port to take more bytes. At 19200 baud the largest
/// frame, a nonce top-up of about 8 KB, takes about 4 s to go out.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// This is the suffix of the file, beside a state directory, that names the port its signer used
/// last.
const MEMORY_SUFFIX: &str = ".port";
const MACOS_DIAL_IN: &str = "/dev/tty.";
const MACOS_CALL_OUT: &str = "/dev/cu.";

/// A `PortInfo` is a serial port the user can pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortInfo {
    /// This is the port's path, such as `/dev/ttyUSB0` or `/dev/cu.usbserial-1`.
    pub path: String,
    /// This is the adapter's USB product string, where the system reports a product string.
    pub product: Option<String>,
}

/// `Ports` is where the window gets serial ports. They are the laptop's own, or stand-ins in tests.
pub trait Ports {
    /// This is the link an opened port gives.
    type Port: Transport + Send + 'static;
    /// `list` gives the serial ports the user can pick from.
    fn list(&self) -> Vec<PortInfo>;
    /// `open` opens the port at `path` as a link to the app.
    fn open(&self, path: &str) -> io::Result<Self::Port>;
}

/// `SerialPorts` are the laptop's own serial ports.
pub struct SerialPorts;

impl Ports for SerialPorts {
    type Port = SerialLink;

    fn list(&self) -> Vec<PortInfo> {
        usb_ports(serialport::available_ports().unwrap_or_default())
    }

    fn open(&self, path: &str) -> io::Result<SerialLink> {
        SerialLink::open(path)
    }
}

/// `usb_ports` returns the USB serial ports in `found`, sorted by path. macOS lists each adapter
/// twice, so the list leaves out the dial-in port (`/dev/tty.*`) of each call-out port
/// (`/dev/cu.*`), which never waits for a carrier.
pub fn usb_ports(found: Vec<SerialPortInfo>) -> Vec<PortInfo> {
    let mut ports: Vec<PortInfo> = found
        .into_iter()
        .filter_map(|port| match port.port_type {
            SerialPortType::UsbPort(usb) => Some(PortInfo {
                path: port.port_name,
                product: usb.product,
            }),
            _ => None,
        })
        .collect();
    let call_out: Vec<String> = ports.iter().map(|port| port.path.clone()).collect();
    ports.retain(|port| match port.path.strip_prefix(MACOS_DIAL_IN) {
        Some(name) => !call_out.contains(&format!("{MACOS_CALL_OUT}{name}")),
        None => true,
    });
    ports.sort_by(|a, b| a.path.cmp(&b.path));
    ports
}

/// `SerialLink` is the link to the app over a serial port, at the app's 19200 baud, 8 data bits,
/// no parity, one stop bit and no flow control. It is opened exclusively, so nothing else on the
/// laptop can use the port.
pub struct SerialLink(Box<dyn serialport::SerialPort>);

impl SerialLink {
    /// `open` opens the port at `path` with the app's line settings.
    pub fn open(path: &str) -> io::Result<Self> {
        let port = serialport::new(path, frostsnap_comms::BAUDRATE)
            .data_bits(DataBits::Eight)
            .parity(Parity::None)
            .stop_bits(StopBits::One)
            .flow_control(FlowControl::None)
            .open()?;
        Ok(SerialLink::new(port))
    }

    /// `new` makes a link over a port already open.
    pub fn new(port: Box<dyn serialport::SerialPort>) -> Self {
        SerialLink(port)
    }
}

impl Transport for SerialLink {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.0.set_timeout(timeout)?;
        match self.0.read(buf) {
            Err(e) if e.kind() == io::ErrorKind::TimedOut => Ok(0),
            // A serial port that reads nothing without timing out is gone.
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            other => other,
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.set_timeout(WRITE_TIMEOUT)?;
        io::Write::write_all(&mut self.0, bytes)
    }
}

/// `remembered` returns the port the signer at `state` used last, if it is remembered.
pub fn remembered(state: &Path) -> Option<String> {
    let path = fs::read_to_string(memory_file(state)).ok()?;
    Some(path.trim().to_owned()).filter(|path| !path.is_empty())
}

/// `remember` records `port` as the one the signer at `state` uses.
pub fn remember(state: &Path, port: &str) -> io::Result<()> {
    fs::write(memory_file(state), format!("{port}\n"))
}

/// `memory_file` names the file beside the state directory, not in it, because everything in a
/// state directory is sealed and this file names no secret.
fn memory_file(state: &Path) -> PathBuf {
    let mut name = state.file_name().unwrap_or_default().to_os_string();
    name.push(MEMORY_SUFFIX);
    state.with_file_name(name)
}
