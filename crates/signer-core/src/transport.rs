//! The byte stream between the signer and the app: a USB serial gadget, a pseudo-terminal, or an
//! in-memory pipe in tests.

use std::io;
use std::time::Duration;

pub trait Transport {
    /// Reads whatever bytes are waiting, waiting up to `timeout` for the first. Returns 0 if
    /// none came.
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;

    /// Writes all of `bytes`. The session writes one whole frame per call.
    ///
    /// If the frame can't reach the app whole (no app is listening, or it stopped reading
    /// partway), return an error of kind `TimedOut`: the session then starts over, and sends
    /// nothing until the app's magic bytes come again. Any other error ends the session.
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()>;
}
