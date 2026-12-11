//! This module loads and stores Bitcoin Core RPC credentials in wiped [`Secret`] buffers.

use std::fmt;
use std::fs::Metadata;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use ofw_secret::Secret;

use crate::cookie_open::open_cookie_file;
use crate::CoreRpcError;

/// Bitcoin Core `.cookie` files are much smaller than 512 bytes, so larger files fail closed.
const MAX_COOKIE_BYTES: usize = 512;

/// One extra byte lets the reader detect files that grow past [`MAX_COOKIE_BYTES`] during a read.
const COOKIE_BUFFER_CAP: usize = MAX_COOKIE_BYTES + 1;

/// This holds RPC Basic auth credentials in wiped [`Secret`] buffers.
///
/// `RpcAuth` implements no `Clone`, `Display`, or `PartialEq`, and its [`fmt::Debug`] prints
/// `RpcAuth(..)` only. Dropping `RpcAuth` wipes both the username and password buffers.
///
/// ```compile_fail
/// use ofw_core_rpc::RpcAuth;
/// use ofw_secret::Secret;
///
/// let password = Secret::from_bytes(b"secret");
/// let auth = RpcAuth::user_password("alice", &password).unwrap();
/// let _copy = auth.clone();
/// ```
///
/// ```compile_fail
/// use ofw_core_rpc::RpcAuth;
/// use ofw_secret::Secret;
///
/// let password = Secret::from_bytes(b"secret");
/// let auth = RpcAuth::user_password("alice", &password).unwrap();
/// let _text = format!("{auth}");
/// ```
pub struct RpcAuth {
    user: Secret,
    password: Secret,
}

impl RpcAuth {
    /// `user_password` validates a username and a password from a [`Secret`] and copies each into
    /// its own wiped buffer.
    ///
    /// # Errors
    ///
    /// Empty credentials, a colon in `user`, invalid UTF-8, or control characters return
    /// [`CoreRpcError::InvalidAuth`].
    pub fn user_password(user: &str, password: &Secret) -> Result<Self, CoreRpcError> {
        build_auth(user.as_bytes(), password.as_bytes(), || {
            CoreRpcError::InvalidAuth
        })
    }

    /// `read_cookie_file` reads a Bitcoin Core `.cookie` file into a fixed-capacity [`Secret`].
    ///
    /// The reader inspects symlink metadata first and opens with `O_NOFOLLOW | O_NONBLOCK` on
    /// macOS and supported Linux architectures. Symlinks, FIFOs, and device nodes at the final
    /// path component therefore fail without blocking `open`. Callers must trust parent
    /// directories. It repeats the metadata check on the open file descriptor. The raw cookie
    /// buffer wipes before `read_cookie_file` returns on both success and failure.
    ///
    /// # Errors
    ///
    /// Missing, unreadable, symlinked, non-regular, oversized, or malformed cookie files return
    /// [`CoreRpcError::InvalidCookie`].
    pub fn read_cookie_file(path: &Path) -> Result<Self, CoreRpcError> {
        check_cookie_metadata(std::fs::symlink_metadata(path))?;
        let mut file = open_cookie_file(path)?;
        check_cookie_metadata(file.metadata())?;
        let raw = allocate_cookie_buffer()?;
        #[cfg(not(test))]
        let mut raw = raw;
        #[cfg(test)]
        let mut raw = Watched(raw);
        let read_len = read_bounded(&mut file, raw.as_mut_bytes())?;
        if read_len == 0 || read_len > MAX_COOKIE_BYTES {
            return Err(CoreRpcError::InvalidCookie);
        }
        parse_cookie_bytes(&raw.as_bytes()[..read_len])
    }

    /// `replace_from_cookie_file` reloads credentials from `path` and wipes the previous buffers.
    ///
    /// # Errors
    ///
    /// Invalid or unreadable cookie files return [`CoreRpcError::InvalidCookie`] and leave the
    /// earlier credentials unchanged.
    pub fn replace_from_cookie_file(&mut self, path: &Path) -> Result<(), CoreRpcError> {
        let fresh = Self::read_cookie_file(path)?;
        let old = std::mem::replace(self, fresh);
        #[cfg(test)]
        let mut old = old;
        #[cfg(test)]
        old.watch_drop();
        drop(old);
        Ok(())
    }

    /// `user` lends the stored username bytes for HTTP Basic authentication.
    pub fn user(&self) -> &[u8] {
        self.user.as_bytes()
    }

    /// `password` lends the stored password bytes for HTTP Basic authentication.
    pub fn password(&self) -> &[u8] {
        self.password.as_bytes()
    }

    #[cfg(test)]
    pub(crate) fn watch_drop(&mut self) {
        ofw_secret::watch::watch(&mut self.user);
        ofw_secret::watch::watch(&mut self.password);
    }
}

impl fmt::Debug for RpcAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RpcAuth(..)")
    }
}

/// This chooses how a Bitcoin Core client obtains and refreshes HTTP Basic credentials.
///
/// `AuthSource` implements no `Clone` or `Display`, and its [`fmt::Debug`] hides credentials and
/// file paths.
pub enum AuthSource {
    /// Use one fixed pair of credentials without reloading on HTTP 401.
    Static(RpcAuth),
    /// Read credentials from a Bitcoin Core `.cookie` file and reload once per call on HTTP 401.
    CookieFile(PathBuf),
}

impl fmt::Debug for AuthSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AuthSource(..)")
    }
}

/// This checks that the file metadata names a regular file within the 512-byte cookie limit.
fn check_cookie_metadata(meta: io::Result<Metadata>) -> Result<(), CoreRpcError> {
    let meta = meta.map_err(|_| CoreRpcError::InvalidCookie)?;
    let size = meta.len();
    if !meta.file_type().is_file() || size == 0 || size > MAX_COOKIE_BYTES as u64 {
        return Err(CoreRpcError::InvalidCookie);
    }
    Ok(())
}

/// This allocates a zero-filled 513-byte [`Secret`] so reads land directly in wiped memory.
fn allocate_cookie_buffer() -> Result<Secret, CoreRpcError> {
    let mut raw =
        Secret::try_with_capacity(COOKIE_BUFFER_CAP).map_err(|_| CoreRpcError::InvalidCookie)?;
    raw.push_bytes(&[0u8; COOKIE_BUFFER_CAP])
        .map_err(|_| CoreRpcError::InvalidCookie)?;
    Ok(raw)
}

/// This fills `buf` from `reader` until EOF or capacity, retrying interrupted reads.
fn read_bounded(reader: &mut impl Read, buf: &mut [u8]) -> Result<usize, CoreRpcError> {
    let mut total = 0;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(count) => total += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(CoreRpcError::InvalidCookie),
        }
    }
    Ok(total)
}

/// This trims trailing line endings, splits at the first colon, and validates both fields.
fn parse_cookie_bytes(raw: &[u8]) -> Result<RpcAuth, CoreRpcError> {
    let trimmed = trim_trailing_line_end(raw);
    let colon = trimmed
        .iter()
        .position(|&byte| byte == b':')
        .ok_or(CoreRpcError::InvalidCookie)?;
    build_auth(&trimmed[..colon], &trimmed[colon + 1..], || {
        CoreRpcError::InvalidCookie
    })
}

/// This removes only trailing CR and LF bytes from a cookie line.
fn trim_trailing_line_end(mut bytes: &[u8]) -> &[u8] {
    while let Some(&last) = bytes.last() {
        if last == b'\r' || last == b'\n' {
            bytes = &bytes[..bytes.len() - 1];
        } else {
            break;
        }
    }
    bytes
}

/// This validates user and password bytes and copies each into a fixed-capacity [`Secret`].
fn build_auth(
    user: &[u8],
    password: &[u8],
    make_err: fn() -> CoreRpcError,
) -> Result<RpcAuth, CoreRpcError> {
    if !is_valid_user(user) || !is_valid_password(password) {
        return Err(make_err());
    }
    let user = copy_to_secret(user).ok_or_else(make_err)?;
    let password = copy_to_secret(password).ok_or_else(make_err)?;
    Ok(RpcAuth { user, password })
}

/// This accepts non-empty UTF-8 usernames without colons or control characters.
fn is_valid_user(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    !text.is_empty() && !text.contains(':') && !text.chars().any(char::is_control)
}

/// This accepts non-empty UTF-8 passwords without control characters.
fn is_valid_password(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    !text.is_empty() && !text.chars().any(char::is_control)
}

/// This copies `bytes` into a new fixed-capacity [`Secret`] without reallocating.
fn copy_to_secret(bytes: &[u8]) -> Option<Secret> {
    let mut secret = Secret::try_with_capacity(bytes.len()).ok()?;
    secret.push_bytes(bytes).ok()?;
    Some(secret)
}

/// In unit tests, this wrapper arms `ofw_secret::watch` before the raw cookie buffer drops.
#[cfg(test)]
struct Watched(Secret);

#[cfg(test)]
impl std::ops::Deref for Watched {
    type Target = Secret;

    fn deref(&self) -> &Secret {
        &self.0
    }
}

#[cfg(test)]
impl std::ops::DerefMut for Watched {
    fn deref_mut(&mut self) -> &mut Secret {
        &mut self.0
    }
}

#[cfg(test)]
impl Drop for Watched {
    fn drop(&mut self) {
        ofw_secret::watch::watch(&mut self.0);
    }
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod tests;
