//! This module invokes Carbon's `EnableSecureEventInput` and `DisableSecureEventInput` calls.

use crate::secure::CarbonHost;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn EnableSecureEventInput() -> i32;
    fn DisableSecureEventInput() -> i32;
}

pub(crate) struct MacCarbonHost;

impl CarbonHost for MacCarbonHost {
    fn enable_secure_input(&mut self) -> i32 {
        // SAFETY: Called on the main AppKit thread while balanced by `SecureInputState`.
        unsafe { EnableSecureEventInput() }
    }

    fn disable_secure_input(&mut self) -> i32 {
        // SAFETY: Called on the main AppKit thread matching a prior successful enable.
        unsafe { DisableSecureEventInput() }
    }
}
