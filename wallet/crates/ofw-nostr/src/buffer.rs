use crate::{Error, Result};
use ofw_secret::{wipe, Secret};
use std::ops::Deref;

/// A fixed-capacity binary encoding. Dropping it wipes the backing allocation.
/// Ordinary equality can reveal where secret bytes first differ.
///
/// ```compile_fail
/// fn equal(a: &ofw_nostr::Encoded, b: &ofw_nostr::Encoded) -> bool {
///     a == b
/// }
/// ```
pub struct Encoded(pub(crate) Secret);
crate::redact!(Encoded);

impl Deref for Encoded {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.0.as_bytes()
    }
}
impl AsRef<[u8]> for Encoded {
    fn as_ref(&self) -> &[u8] {
        self
    }
}
#[cfg(test)]
impl<T: AsRef<[u8]>> PartialEq<T> for Encoded {
    fn eq(&self, other: &T) -> bool {
        self.as_ref() == other.as_ref()
    }
}

#[cfg(test)]
impl Drop for Encoded {
    fn drop(&mut self) {
        ofw_secret::watch::watch(&mut self.0);
    }
}

/// UTF-8 event content or JSON in wiping storage. Borrow the text only as
/// long as needed. Printing the wrapper never reveals the payload.
/// The text can encode secret bytes, so it omits ordinary equality.
///
/// ```compile_fail
/// fn equal(a: &ofw_nostr::Text, b: &ofw_nostr::Text) -> bool {
///     a == b
/// }
/// ```
pub struct Text(Encoded);
crate::redact!(Text);
impl Text {
    pub(crate) fn checked(bytes: Encoded) -> Result<Self> {
        std::str::from_utf8(&bytes).map_err(|_| Error::Message)?;
        Ok(Self(bytes))
    }
    fn copy_string(source: &mut Vec<u8>) -> Self {
        let bytes = Temporary(source);
        let len = bytes.0.len();
        // A truncated string can still hold plaintext beyond its end.
        bytes.0.resize(bytes.0.capacity(), 0);
        Self(Encoded(Secret::from_bytes(&bytes.0[..len])))
    }
    /// Borrow the text without copying it to an ordinary string.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("Text only admits immutable UTF-8")
    }
}
impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Self(Encoded(Secret::from_bytes(s.as_bytes())))
    }
}
impl From<String> for Text {
    fn from(s: String) -> Self {
        Self::copy_string(&mut s.into_bytes())
    }
}
impl Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl AsRef<str> for Text {
    fn as_ref(&self) -> &str {
        self
    }
}
#[cfg(test)]
impl<T: AsRef<str>> PartialEq<T> for Text {
    fn eq(&self, other: &T) -> bool {
        self.as_str() == other.as_ref()
    }
}

pub(crate) struct Temporary<T: AsMut<[u8]>>(pub T);
impl<T: AsMut<[u8]>> Drop for Temporary<T> {
    fn drop(&mut self) {
        wipe(self.0.as_mut());
    }
}

// Borrow the original slots so installing a guard cannot copy a key.
pub(crate) struct TemporaryPair<'a>(pub &'a mut secp256k1::Keypair);
pub(crate) struct TemporaryScalar<'a>(pub &'a mut secp256k1::SecretKey);

impl Drop for TemporaryPair<'_> {
    fn drop(&mut self) {
        self.0.non_secure_erase();
    }
}

impl Drop for TemporaryScalar<'_> {
    fn drop(&mut self) {
        self.0.non_secure_erase();
    }
}

#[test]
fn copying_truncated_text_wipes_the_full_source_allocation() {
    let mut text = String::with_capacity(64);
    text.push_str("keep stale secret");
    text.truncate("keep".len());
    let mut source = text.into_bytes();
    let capacity = source.capacity();
    let copy = Text::copy_string(&mut source);
    assert_eq!(copy.as_str(), "keep");
    assert_eq!(source.len(), capacity);
    assert!(source.iter().all(|&byte| byte == 0));
}
