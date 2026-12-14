//! Names of the entries that a desktop wallet directory may hold.

#![forbid(unsafe_code)]

use ofw_keyslot::STATE_DIR_PREFIX;

/// The live `ofw-keyslot` keyring file.
pub(crate) const KEYRING_FILE: &str = "keyring";

/// The staging file that `ofw-keyslot` renames over `keyring`.
pub(crate) const KEYRING_TEMP_FILE: &str = "keyring.tmp";

/// The sealed state file inside each `state-<16 hex>` directory.
pub(crate) const STATE_FILE: &str = "state";

/// The staging file that a live write renames over `state`.
pub(crate) const STATE_TEMP_FILE: &str = "state.tmp";

/// Reports whether `name` is an exact `state-<16 hex>` generation directory name of either case.
pub(crate) fn is_hex_state_dir(name: &str) -> bool {
    name.strip_prefix(STATE_DIR_PREFIX)
        .is_some_and(|hex| hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}
