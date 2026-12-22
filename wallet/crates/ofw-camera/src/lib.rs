//! Camera access for animated QR replies from offline signers.
//!
//! Device access is specific to macOS. Reading the current permission and
//! enumerating cameras never request access.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::disallowed_types, clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

mod frames;
#[cfg(target_os = "macos")]
mod mac;
mod scanner;
pub use frames::Frames;
pub use scanner::{Progress, Scanner, State, MAX_STREAMS};
#[cfg(target_os = "macos")]
mod capture;
#[cfg(target_os = "macos")]
pub use capture::Capture;
#[cfg(target_os = "macos")]
pub use mac::{authorization, devices, request_access};

#[cfg(test)]
mod tests;

/// The camera permission of the calling application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Authorization {
    /// A decision is pending or the application has never asked.
    NotDetermined,
    /// System policy prevents access.
    Restricted,
    /// The user refused access.
    Denied,
    /// The application can open a camera.
    Authorized,
}

/// Where a camera faces, as reported by the device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Position {
    /// The camera has no known orientation.
    Unspecified,
    /// Faces away from the user.
    Back,
    /// Faces the user.
    Front,
}

/// One video capture device at discovery time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Device {
    /// Opaque identifier for selecting this camera.
    pub id: String,
    /// Localized display name. Several cameras may share it.
    pub name: String,
    /// Camera orientation.
    pub position: Position,
}

/// Reasons a camera operation could not proceed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Camera access must be granted before creating a capture input.
    Permission(Authorization),
    /// The host bundle needs a nonempty NSCameraUsageDescription before prompting or opening.
    MissingUsageDescription,
    /// The frame slot could not reserve its pixel buffer.
    Allocation,
    /// The system could not perform the camera operation.
    Unavailable,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Permission(state) => write!(f, "camera access is {state:?}"),
            Self::MissingUsageDescription => f.write_str("missing camera usage description"),
            Self::Allocation => f.write_str("could not allocate the camera frame buffer"),
            Self::Unavailable => f.write_str("camera service unavailable"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(any(target_os = "macos", test))]
impl Device {
    fn from_bytes(id: &[u8], name: &[u8], position: isize) -> Option<Self> {
        if id.is_empty() {
            return None;
        }
        Some(Self {
            id: std::str::from_utf8(id).ok()?.to_owned(),
            name: std::str::from_utf8(name).ok()?.to_owned(),
            // AVCaptureDevicePosition is an NSInteger.
            position: match position {
                1 => Position::Back,
                2 => Position::Front,
                _ => Position::Unspecified,
            },
        })
    }
}

#[cfg(any(target_os = "macos", test))]
fn authorization_from(status: isize) -> Result<Authorization, Error> {
    // AVAuthorizationStatus is an NSInteger.
    match status {
        0 => Ok(Authorization::NotDetermined),
        1 => Ok(Authorization::Restricted),
        2 => Ok(Authorization::Denied),
        3 => Ok(Authorization::Authorized),
        _ => Err(Error::Unavailable),
    }
}

#[cfg(any(target_os = "macos", test))]
fn request_if_needed(
    status: Result<Authorization, Error>,
    request: impl FnOnce() -> Result<(), Error>,
) -> Result<Authorization, Error> {
    if status? == Authorization::NotDetermined {
        request()?;
    }
    status
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn require_access(state: Authorization) -> Result<(), Error> {
    if state == Authorization::Authorized {
        Ok(())
    } else {
        Err(Error::Permission(state))
    }
}

#[cfg(any(target_os = "macos", test))]
fn preflight(
    description: bool,
    status: impl FnOnce() -> Result<Authorization, Error>,
) -> Result<(), Error> {
    if !description {
        return Err(Error::MissingUsageDescription);
    }
    require_access(status()?)
}
