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
