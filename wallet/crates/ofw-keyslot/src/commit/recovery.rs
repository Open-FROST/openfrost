//! Never let a second adapter panic preempt recovery or replace the first panic.

use super::{verify_owner, Created, Env, Recovery, Store};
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
        if matches!(self.recovery, Recovery::NativeOnly)
            && (self.new_keychain.is_some() || !self.enclave.is_empty())
        {
            // Platform cleanup may have changed who owns the pending item.
            let retry = catch_unwind(AssertUnwindSafe(|| {
                verify_owner(env, owner)?;
                self.delete_native(env, None)
            }));
            if let Err(payload) = retry {
                discard(payload);
            }
        }
        if let Some(payload) = rollback_panic {
            discard(payload);
        }
    }
}

fn discard(payload: Box<dyn std::any::Any + Send>) {
    // A destructor panic can carry an ordinary owned value. Give it its own
    // guard too. Stop if that destructor also panics, since it can repeat forever.
    if let Err(nested) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
        if let Err(recurring) = catch_unwind(AssertUnwindSafe(|| drop(nested))) {
            std::mem::forget(recurring);
        }
    }
}
