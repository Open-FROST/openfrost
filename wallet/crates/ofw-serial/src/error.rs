use std::{fmt, io};

/// A serial discovery or transport failure. Errors exclude device-supplied strings.
#[derive(Debug)]
pub enum Error {
    /// The deadline expired before any bytes were transferred.
    Timeout,
    /// The device vanished or its peer hung up.
    Disconnected,
    /// A process already has exclusive access.
    Busy,
    /// The file is not a terminal.
    NotTerminal,
    /// The terminal did not apply all required line settings.
    SettingsRejected,
    /// The port path is invalid or too long.
    InvalidPath,
    /// The system reported an I/O error.
    Io(io::Error),
    /// IOKit could not enumerate the serial registry.
    Registry(i32),
    /// IOKit invalidated the iterator before the scan completed.
    ScanInvalidated,
    /// Too many kernel entries for one scan.
    ScanLimit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => f.write_str("serial deadline expired"),
            Self::Disconnected => f.write_str("serial device disconnected"),
            Self::Busy => f.write_str("serial device is busy"),
            Self::NotTerminal => f.write_str("expected a terminal device"),
            Self::SettingsRejected => f.write_str("terminal rejected serial settings"),
            Self::InvalidPath => f.write_str("invalid serial device path"),
            Self::Io(error) => error.fmt(f),
            Self::Registry(code) => write!(f, "serial registry error {code}"),
            Self::ScanInvalidated => f.write_str("serial registry scan invalidated"),
            Self::ScanLimit => f.write_str("too many entries in serial registry"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl Error {
    pub(crate) fn port(error: io::Error) -> Self {
        match error.raw_os_error() {
            Some(libc::ENOENT | libc::ENODEV | libc::ENXIO | libc::EIO | libc::EPIPE) => {
                Self::Disconnected
            }
            #[cfg(target_os = "macos")]
            Some(libc::EPWROFF | libc::EDEVERR) => Self::Disconnected,
            Some(libc::EBUSY) => Self::Busy,
            Some(libc::ENOTTY) => Self::NotTerminal,
            _ => Self::Io(error),
        }
    }
}
