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

/// Track TLS record boundaries across TCP reads and WebSocket polls.
#[derive(Default)]
pub struct ReadProgress {
    idle: Cell<Option<Instant>>,
    started: Cell<bool>,
    header: [u8; HEADER],
    used: usize,
    remaining: usize,
}

impl ReadProgress {
    /// Begin a poll without forgetting a partial record.
    pub fn begin_poll(&self, idle: Instant) {
        self.idle.set(Some(idle));
    }

    /// Count bytes from the start of TCP, even across short reads.
    pub fn ciphertext(&mut self, mut bytes: &[u8]) {
        if self.idle.get().is_some() && !bytes.is_empty() {
            self.started.set(true);
        }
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

    /// Only a quiet poll at a record boundary may wait for the first byte.
    pub fn idle_deadline(&self) -> Option<Instant> {
        self.idle
            .get()
            .filter(|_| !self.started.get() && !self.partial())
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
        let n = attempt(idle.unwrap_or(end), stop, idle.is_none(), timer, read)?;
        super::checked_read(n, timer)
    }

    /// TLS returned plaintext, possibly from an earlier read.
    pub fn plaintext(&self) {
        self.idle.set(None);
    }

    /// Return whether the poll was empty. Ciphertext alone cannot end the wait.
    pub fn finish_poll(&self) -> io::Result<bool> {
        // TLS may consume empty records until the frame deadline. Only
        // a poll with no incoming bytes can return to the idle wait.
        let started = self.started.take();
        let empty = self.idle.take().is_some();
        if empty && (started || self.partial()) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(empty)
    }
}
