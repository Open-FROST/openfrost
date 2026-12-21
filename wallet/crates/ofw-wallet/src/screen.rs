//! This module holds the one secret rule of the crate.
//!
//! Every string that an input decodes to passes the secret scan before any other check of the
//! input. [`WalletError::PrivateKeyRefused`] therefore wins over every other error. Only the size
//! cap of the whole input runs first, because that cap bounds the scan. Each string keeps its own
//! decode budget, as the per-field ruling in the module doc says.

use ofw_json::Value;

use crate::WalletError;

/// Refuses `text` when it holds secret key material.
pub(crate) fn refuse_secret(text: &str) -> Result<(), WalletError> {
    if crate::descriptor::contains_secret_key_material(text) {
        return Err(WalletError::PrivateKeyRefused);
    }
    Ok(())
}

/// Refuses `value` when any object key or any string inside `value` holds secret key material.
///
/// The JSON depth limits of each format bound the recursion.
pub(crate) fn refuse_json_secrets(value: &Value) -> Result<(), WalletError> {
    match value {
        Value::String(text) => refuse_secret(text),
        Value::Array(items) => items.iter().try_for_each(refuse_json_secrets),
        Value::Object(members) => members.iter().try_for_each(|(key, item)| {
            refuse_secret(key)?;
            refuse_json_secrets(item)
        }),
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
    }
}

use ofw_secret::Secret;
/// Check watch-only text before storing or publishing it. Also recognize
/// ASCII key characters escaped in a payment URI or JSON string. Callers
/// must cap the input and wipe their own buffers on refusal.
pub fn screen_input(text: &str) -> Result<(), WalletError> {
    refuse_secret(text)?;
    if !text.contains(['%', '\\']) {
        return Ok(());
    }
    let mut decoded = Secret::with_capacity(text.len());
    let mut bytes = text.as_bytes();
    while let Some((&head, tail)) = bytes.split_first() {
        let escaped = match head {
            b'%' => hex_pair(tail).map(|b| (b, 2)),
            b'\\' if tail.starts_with(b"u00") => hex_pair(&tail[3..]).map(|b| (b, 5)),
            _ => None,
        };
        let (byte, count) = escaped.unwrap_or((head, 0));
        // Non-ASCII bytes are token boundaries in the key scan.
        decoded
            .push(if byte.is_ascii() { byte } else { b' ' })
            .map_err(|_| WalletError::PrivateKeyRefused)?;
        bytes = &tail[count..];
    }
    let ascii =
        std::str::from_utf8(decoded.as_bytes()).map_err(|_| WalletError::PrivateKeyRefused)?;
    refuse_secret(ascii)
}
fn hex_pair(input: &[u8]) -> Option<u8> {
    let [a, b, ..] = *input else {
        return None;
    };
    let (hi, lo) = (char::from(a).to_digit(16)?, char::from(b).to_digit(16)?);
    Some((hi * 16 + lo) as u8)
}
