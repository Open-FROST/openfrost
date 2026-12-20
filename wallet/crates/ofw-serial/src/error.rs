use std::{fmt, io};

/// A serial discovery or transport failure. Errors exclude device-supplied strings.
#[derive(Debug)]
pub enum Error {
    /// The system reported an I/O error.
    Io(io::Error),
    /// IOKit could not enumerate the serial registry.
    Registry(i32),
    /// Too many kernel entries for one scan.
    ScanLimit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Registry(code) => write!(f, "serial registry error {code}"),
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
