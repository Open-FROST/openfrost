//! Exact tag grammar validation for `OFWPEND1` pending Enclave key entries.

use crate::format::Platform;
use crate::keys::StoreId;

/// Application-tag prefix for desktop Touch ID keys.
pub(crate) const WALLET_KS_PREFIX: &str = "org.openfrost.wallet.ks.";

/// Application-tag prefix for Mac signer Touch ID keys.
#[cfg(feature = "mac-signer")]
pub(crate) const SIGNER_KS_PREFIX: &str = "org.openfrost.signer.ks.";

/// Application-tag prefix for Mac signer chip-binding keys.
pub(crate) const SIGNER_BIND_PREFIX: &str = "org.openfrost.signer.bind.";

const HEX_ID_LEN: usize = 32;
const HEX_SALT8_LEN: usize = 16;

/// Returns whether `tag` is a Mac signer binding tag (`org.openfrost.signer.bind.*`).
pub(crate) fn is_binding_tag(tag: &str) -> bool {
    tag.starts_with(SIGNER_BIND_PREFIX)
}

/// Returns whether `tag` is a valid lowercase-ASCII Enclave tag for `platform` and `store_id`.
pub(crate) fn is_valid_tag(platform: Platform, store_id: StoreId, tag: &str) -> bool {
    if !tag.is_ascii() {
        return false;
    }
    let store_hex = store_id.to_hex();
    match platform {
        Platform::Phone => false,
        Platform::Desktop => tag
            .strip_prefix(WALLET_KS_PREFIX)
            .is_some_and(|rest| is_ks_suffix(rest, &store_hex)),
        #[cfg(feature = "mac-signer")]
        Platform::MacSigner => {
            tag.strip_prefix(SIGNER_KS_PREFIX)
                .is_some_and(|rest| is_ks_suffix(rest, &store_hex))
                || tag
                    .strip_prefix(SIGNER_BIND_PREFIX)
                    .is_some_and(|rest| is_lower_hex(rest, HEX_ID_LEN))
        }
    }
}

/// Validates `<store32>.<slot32>.<salt16>` with exact store id and lowercase hex digits.
pub(crate) fn is_ks_suffix(rest: &str, store_hex: &str) -> bool {
    let mut parts = rest.split('.');
    let (Some(store), Some(slot), Some(salt8), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    store == store_hex && is_lower_hex(slot, HEX_ID_LEN) && is_lower_hex(salt8, HEX_SALT8_LEN)
}

/// Validates an exact lowercase hex string of length `len`.
pub(crate) fn is_lower_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
