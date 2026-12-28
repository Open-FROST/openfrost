//! Each call that changes the disk, and each read that decides what an undo or an erase may
//! delete, passes a numbered fault point first.
//!
//! A release build compiles each point to nothing. A test numbers the calls on its own thread. The
//! test fails one chosen call, or crashes at one call by failing that call and every later call.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io;

/// Runs before one numbered call. A release build always lets the call run.
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn point(_op: &'static str) -> io::Result<()> {
    Ok(())
}

/// Runs before one numbered call. The thread's plan can make the call fail.
#[cfg(test)]
pub(crate) fn point(op: &'static str) -> io::Result<()> {
    plan::hit(op, false, None)
}

/// Record the file a write changes, or the directory an unlink changes, independently
/// of the descriptor passed to the next sync.
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn change(op: &'static str, _file: &File, _temp: bool) -> io::Result<()> {
    point(op)
}

#[cfg(test)]
pub(crate) fn change(op: &'static str, file: &File, temp: bool) -> io::Result<()> {
    plan::hit(op, temp, Some(file))
}

/// A temporary file may be removed even outside an erase record.
pub(crate) fn point_on(op: &'static str, dir: &File, name: &str) -> io::Result<()> {
    use crate::layout::{ERASE_TEMP_FILE, KEYRING_TEMP_FILE, STATE_TEMP_FILE};
    let temp = [ERASE_TEMP_FILE, KEYRING_TEMP_FILE, STATE_TEMP_FILE].contains(&name);
    change(op, dir, temp)
}

/// The test-only plan that numbers the calls and picks the ones that fail.
#[cfg(test)]
pub(crate) mod plan {
    use std::cell::RefCell;
    use std::fs::{self, File};
    use std::io;
    use std::path::{Path, PathBuf};

    use crate::fs_open::metadata_dev_ino;
    use crate::layout::{is_hex_state_dir, STATE_FILE, STATE_TEMP_FILE};

    /// How a plan treats the numbered call that it targets.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Mode {
        /// Only the target call fails, as a disk or a keychain does now and then.
        FailOnce,
        /// The target call and every later call fail, as if the process died at the target.
        Crash,
    }

    /// Records one numbered call, and whether the watched directory held an erase record and a
    /// keyring before the call. `temp` marks the removal of a temporary file.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct Call {
        pub(crate) op: &'static str,
        pub(crate) recorded: bool,
        pub(crate) committed: bool,
        pub(crate) temp: bool,
        /// Path relative to the watched wallet, matched to the descriptor at the barrier.
        pub(crate) synced: Option<PathBuf>,
        /// Descriptor at the write, wipe or removal, before the sync.
        pub(crate) changed: Option<PathBuf>,
    }

    #[derive(Default)]
    struct Plan {
        calls: Vec<Call>,
        target: Option<(usize, Mode)>,
        watch: Option<PathBuf>,
    }

    impl Plan {
        fn holds(&self, name: &str) -> bool {
            self.watch
                .as_ref()
                .is_some_and(|dir| dir.join(name).exists())
        }
    }

    thread_local! {
        static PLAN: RefCell<Plan> = RefCell::new(Plan::default());
    }

    /// Numbers one call and reports whether the plan fails the call.
    pub(crate) fn hit(op: &'static str, temp: bool, file: Option<&File>) -> io::Result<()> {
        PLAN.with(|plan| {
            let mut plan = plan.borrow_mut();
            let index = plan.calls.len();
            let recorded = plan.holds(crate::layout::ERASE_FILE);
            let committed = plan.holds(crate::layout::KEYRING_FILE);
            let object = file
                .zip(plan.watch.as_deref())
                .and_then(|(fd, dir)| identify(fd, dir));
            let (synced, changed) = if op == "sync" {
                (object, None)
            } else {
                (None, object)
            };
            plan.calls.push(Call {
                synced,
                changed,
                op,
                recorded,
                committed,
                temp,
            });
            match plan.target {
                Some((at, Mode::FailOnce)) if index == at => Err(injected()),
                Some((at, Mode::Crash)) if index >= at => Err(injected()),
                _ => Ok(()),
            }
        })
    }

    /// Match the actual descriptor, even if the caller accidentally passed another directory.
    /// An unrecognized descriptor stays unknown and fails the target comparison.
    fn identify(file: &File, dir: &Path) -> Option<PathBuf> {
        let id = metadata_dev_ino(&file.metadata().ok()?);
        let matches = |path: &Path| {
            fs::symlink_metadata(path).is_ok_and(|meta| metadata_dev_ino(&meta) == id)
        };
        if matches(dir.parent()?) {
            return Some("..".into());
        }
        if matches(dir) {
            return Some(".".into());
        }
        for entry in fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name();
            if matches(&entry.path()) {
                return Some(name.into());
            }
            if name.to_str().is_some_and(is_hex_state_dir) && entry.file_type().ok()?.is_dir() {
                for leaf in [STATE_FILE, STATE_TEMP_FILE] {
                    if matches(&entry.path().join(leaf)) {
                        return Some(Path::new(&name).join(leaf));
                    }
                }
            }
        }
        None
    }

    /// Starts numbering from zero and arms `target`, or numbers without faults for `None`.
    pub(crate) fn arm(target: Option<(usize, Mode)>) {
        arm_watching(target, None);
    }

    /// Arms `target` and notes before each call whether `watch` holds an erase record.
    pub(crate) fn arm_watching(target: Option<(usize, Mode)>, watch: Option<PathBuf>) {
        PLAN.with(|plan| {
            *plan.borrow_mut() = Plan {
                calls: Vec::new(),
                target,
                watch,
            }
        });
    }

    /// Disarms the plan and returns the names of the calls that it numbered.
    pub(crate) fn disarm() -> Vec<&'static str> {
        disarm_calls().into_iter().map(|call| call.op).collect()
    }

    /// Disarms the plan and returns the calls that it numbered.
    pub(crate) fn disarm_calls() -> Vec<Call> {
        PLAN.with(|plan| std::mem::take(&mut *plan.borrow_mut()).calls)
    }

    /// An I/O error that no code path mistakes for a missing entry or a wrong file type.
    fn injected() -> io::Error {
        io::Error::from_raw_os_error(libc::EIO)
    }
}

#[cfg(test)]
mod tests {
    use super::plan::{arm, disarm, Mode};
    use super::point;

    fn three_calls() -> [bool; 3] {
        [point("a").is_ok(), point("b").is_ok(), point("c").is_ok()]
    }

    #[test]
    fn a_plan_fails_its_target_once_or_crashes_from_it_on() {
        arm(Some((1, Mode::FailOnce)));
        assert_eq!(three_calls(), [true, false, true]);
        assert_eq!(disarm(), ["a", "b", "c"]);
        arm(Some((1, Mode::Crash)));
        assert_eq!(three_calls(), [true, false, false]);
        arm(None);
        assert_eq!(three_calls(), [true, true, true]);
        assert_eq!(disarm().len(), 3);
    }
}
