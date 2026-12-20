//! Setup and release operations use the same interrupted-call handling.

use crate::Error;
use std::io;

pub(super) fn retry_interrupted<T>(
    mut attempt: impl FnMut() -> Result<T, Error>,
) -> Result<T, Error> {
    loop {
        match attempt() {
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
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
