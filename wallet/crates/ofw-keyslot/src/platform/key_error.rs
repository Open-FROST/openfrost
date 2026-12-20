use core::fmt;

/// This enum names the error returned by a platform key adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// The user cancelled the authentication prompt.
    Cancelled,
    /// The hardware key was permanently invalidated.
    Voided,
    /// No key exists under the requested alias.
    NotFound,
    /// The phone is currently locked.
    DeviceLocked,
    /// The hardware keystore is unavailable or failed.
    Unavailable,
    /// The key's answer was 32 zero bytes, so the adapter zeroed or never wrote the buffer.
    ///
    /// This crate raises this code after the adapter returns, and an adapter never returns this
    /// code.
    BlankAnswer,
    /// The desktop keychain returned a secret whose length is not 32 bytes.
    InvalidSecretLength,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            KeyError::Cancelled => "the hardware key prompt was cancelled",
            KeyError::Voided => "the hardware key was permanently invalidated",
            KeyError::NotFound => "the hardware key alias was not found",
            KeyError::DeviceLocked => "the device is locked",
            KeyError::Unavailable => "the hardware keystore is unavailable",
            KeyError::InvalidSecretLength => "the keychain secret has the wrong length",
            KeyError::BlankAnswer => "the hardware key gave a blank answer",
        })
    }
}

impl std::error::Error for KeyError {}
