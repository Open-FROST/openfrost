//! Never let a second adapter panic preempt recovery or replace the first panic.

use super::{verify_owner, Created, Env, Recovery, Store};
use crate::pending::discard_panic;
use std::panic::{catch_unwind, AssertUnwindSafe};

impl Created {
    pub(super) fn recover(&mut self, env: &mut Env<'_>, owner: Option<&Store>) {
        let mut rollback_panic = None;
        if matches!(self.recovery, Recovery::All) {
            match catch_unwind(AssertUnwindSafe(|| self.rollback(env, owner, None))) {
                // Guard refusals and ordinary errors are final.
                Ok(_) => return,
                Err(payload) => rollback_panic = Some(payload),
            }
        }
        if matches!(self.recovery, Recovery::NativeOnly) && self.has_retryable_native() {
            // Platform cleanup may have changed who owns the pending item.
            let retry = catch_unwind(AssertUnwindSafe(|| {
                verify_owner(env, owner)?;
                self.delete_native(env, owner, None)
            }));
            if let Err(payload) = retry {
                discard_panic(payload);
            }
        }
        if let Some(payload) = rollback_panic {
            discard_panic(payload);
        }
    }
}
