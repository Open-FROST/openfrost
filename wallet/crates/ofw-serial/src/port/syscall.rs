//! Setup and release operations use the same interrupted-call handling.

use crate::Error;
use std::io;

// Setup and Drop have no transfer deadline. Bound the retries for each operation.
const MAX_RETRIES: usize = 8;

pub(super) fn retry_interrupted<T>(
    mut attempt: impl FnMut() -> Result<T, Error>,
) -> Result<T, Error> {
    for _ in 0..MAX_RETRIES {
        match attempt() {
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
    attempt()
}

pub(super) fn check(mut call: impl FnMut() -> libc::c_int) -> Result<(), Error> {
    retry_interrupted(|| {
        if call() < 0 {
            return Err(Error::port(io::Error::last_os_error()));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_storm_returns_the_last_interruption() {
        const MAX_CALLS: usize = 9;
        let mut calls = 0;
        let result = retry_interrupted(|| {
            calls += 1;
            if calls > MAX_CALLS {
                return Ok(());
            }
            Err(Error::port(io::Error::from_raw_os_error(libc::EINTR)))
        });
        assert!(matches!(result, Err(Error::Io(e)) if e.raw_os_error() == Some(libc::EINTR)));
        assert_eq!(calls, MAX_CALLS);
    }

    #[test]
    fn interrupted_setup_retries_only_the_interrupted_operation() {
        let interrupted = || Err(Error::port(io::Error::from_raw_os_error(libc::EINTR)));
        let mut calls = [interrupted(), interrupted(), Ok(())].into_iter();
        retry_interrupted(|| calls.next().unwrap()).unwrap();
        assert_eq!(calls.len(), 0);
        let mut failed = [interrupted(), Err(Error::Busy), Ok(())].into_iter();
        assert!(matches!(
            retry_interrupted(|| failed.next().unwrap()),
            Err(Error::Busy)
        ));
        assert_eq!(failed.len(), 1);
    }
}
