//! Redacted platform error types for root I/O, sealed state and the desktop version floor.

use core::fmt;
use std::io;

/// This error describes a [`super::Root`] filesystem failure without carrying paths or secrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoError {
    op: &'static str,
    kind: io::ErrorKind,
}

impl IoError {
    /// Creates an [`IoError`] naming the failing operation and I/O error kind.
    pub const fn new(op: &'static str, kind: io::ErrorKind) -> Self {
        Self { op, kind }
    }

    /// Returns the static operation name that failed.
    pub const fn op(self) -> &'static str {
        self.op
    }

    /// Returns the underlying [`io::ErrorKind`].
    pub const fn kind(self) -> io::ErrorKind {
        self.kind
    }

    /// Returns whether another session already holds the store root's exclusive lock.
    pub const fn is_in_use(self) -> bool {
        matches!(
            (self.op.as_bytes(), self.kind),
            (b"lock", io::ErrorKind::WouldBlock)
        )
    }
}

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_in_use() {
            return f.write_str("the store is in use");
        }
        if self.kind == io::ErrorKind::Unsupported {
            return write!(f, "root storage operation {} is unsupported", self.op);
        }
        write!(f, "root storage failed during {}", self.op)
    }
}

impl std::error::Error for IoError {}

/// This enum describes a [`super::States`] failure on the caller's sealed state directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    /// Underlying storage I/O failed while writing, checking or adopting state.
    Io,
    /// Sealed state failed integrity or decryption checks under the state key.
    Corrupt,
    /// The state directory backend is unavailable.
    Unavailable,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            StateError::Io => "state directory storage failed",
            StateError::Corrupt => "state directory failed authentication or integrity checks",
            StateError::Unavailable => "state directory backend is unavailable",
        })
    }
}

impl std::error::Error for StateError {}

/// This enum describes a desktop [`super::VersionFloor`] read or update failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloorError {
    /// The OS keychain floor store is unavailable.
    Unavailable,
    /// Reading or updating the floor item failed.
    Io,
}

impl fmt::Display for FloorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FloorError::Unavailable => "the version floor store is unavailable",
            FloorError::Io => "reading or updating the version floor failed",
        })
    }
}

impl std::error::Error for FloorError {}
