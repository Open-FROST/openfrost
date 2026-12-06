//! This module invokes Carbon's `EnableSecureEventInput` and `DisableSecureEventInput` calls.

use crate::secure::SecureInputTransition;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn EnableSecureEventInput() -> i32;
    fn DisableSecureEventInput() -> i32;
}

pub(crate) fn apply_secure_input(step: SecureInputTransition) {
    match step {
        SecureInputTransition::None => {}
        SecureInputTransition::Enable => {
            // SAFETY: Called on the main AppKit thread while balanced by `SecureInputState`.
            let _ = unsafe { EnableSecureEventInput() };
        }
        SecureInputTransition::Disable => {
            // SAFETY: Called on the main AppKit thread matching a prior `EnableSecureEventInput`.
            let _ = unsafe { DisableSecureEventInput() };
        }
    }
}
