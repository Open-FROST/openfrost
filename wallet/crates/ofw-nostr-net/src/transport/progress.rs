//! Track record boundaries for scheduling. TLS still validates and decodes all records.
use super::{attempt, IoTimer, Stop};
use std::{
    cell::Cell,
    io,
    time::{Duration, Instant},
};

// The TLS record header has a type, two version bytes and a two-byte length.
const HEADER: usize = 5;
const LENGTH: usize = 3;

#[derive(Default)]
pub(super) struct ReadProgress {
    pub(super) idle: Cell<Option<Instant>>,
    header: [u8; HEADER],
    used: usize,
    remaining: usize,
}

impl ReadProgress {
    // Track the byte count from the start of TCP, even across short reads.
    // An empty application record can end without delivering any plaintext.
    pub(super) fn ciphertext(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            if self.remaining > 0 {
                let n = self.remaining.min(bytes.len());
                self.remaining -= n;
                bytes = &bytes[n..];
                continue;
            }
            let n = (HEADER - self.used).min(bytes.len());
            self.header[self.used..self.used + n].copy_from_slice(&bytes[..n]);
            self.used += n;
            bytes = &bytes[n..];
            if self.used == HEADER {
                let len = [self.header[LENGTH], self.header[LENGTH + 1]];
                self.remaining = usize::from(u16::from_be_bytes(len));
                self.used = 0;
            }
        }
    }

    fn partial(&self) -> bool {
        self.used != 0 || self.remaining != 0
    }

    pub(super) fn idle_deadline(&self) -> Option<Instant> {
        self.idle.get().filter(|_| !self.partial())
    }

    pub(super) fn read_until(
        &self,
        end: Instant,
        stop: Option<&Stop>,
        timer: &impl IoTimer,
        read: impl FnMut(Duration) -> io::Result<usize>,
    ) -> io::Result<usize> {
        let idle = self.idle_deadline();
        // A session timer can wake a partial read. Only the frame deadline
        // may end it with a timeout visible to TLS or WebSocket framing.
        attempt(idle.unwrap_or(end), stop, idle.is_none(), timer, read)
    }

    pub(super) fn plaintext(&self) {
        self.idle.set(None);
    }

    pub(super) fn finish_poll(&self) -> io::Result<()> {
        // read_step can report idle before the first WebSocket byte even
        // when TLS timed out in the middle of a record.
        if self.idle.take().is_some() && self.partial() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}
