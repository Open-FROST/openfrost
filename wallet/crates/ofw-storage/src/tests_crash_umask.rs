//! A crash sweep of erase under a restrictive umask, which clears owner bits of every new entry.
//! Each new entry then gets its own numbered `fchmod`, and the sweep stops and fails that call
//! too. The umask is process-wide, so the sweep runs in a child copy of the test binary.

#![forbid(unsafe_code)]

use crate::tests_crash_fixtures::Erase;
use crate::tests_umask::in_restrictive_umask;

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_under_a_restrictive_umask() {
    let test = "tests_crash_umask::every_call_of_an_erase_under_a_restrictive_umask";
    in_restrictive_umask(test, || {
        crate::tests_crash_erase::every_call_of(Erase::Fresh)
    });
}
