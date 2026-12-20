//! Distinguish an unavailable relay from a failed query on an open connection.
use crate::{
    connection::connect_until, pump, worker::Control, Endpoint, Error, Update, CONNECT_LIMIT,
};
use ofw_nostr::Random;
use std::{
    thread,
    time::{Duration, Instant},
};

const FIRST_MS: u64 = 250;
const CAP_MS: u64 = 30_000;
const STABLE: Duration = Duration::from_secs(30);

pub(crate) struct Backoff(u64);

impl Default for Backoff {
    fn default() -> Self {
        Self(FIRST_MS)
    }
}

impl Backoff {
    // Draw in the upper half of the window, including both endpoints.
    // The product fits u64 even at the cap.
    pub(crate) fn next(&mut self, random: &mut Random<'_>) -> Result<Duration, Error> {
        let mut bytes = [0; size_of::<u32>()];
        random(&mut bytes).map_err(|_| Error::Entropy)?;
        let sample = u64::from(u32::from_le_bytes(bytes));
        let floor = self.0 / 2;
        let offset = (sample * (self.0 - floor + 1)) >> u32::BITS;
        self.0 = (self.0 * 2).min(CAP_MS);
        Ok(Duration::from_millis(floor + offset))
    }
}

struct Retry {
    backoff: Backoff,
    // One shared connection window across quick failures and backoff sleeps.
    mark_at: Option<Instant>,
}

pub(crate) fn run(
    endpoint: &Endpoint,
    deadline: Instant,
    clock: &dyn Fn() -> Duration,
    random: &mut Random<'_>,
    control: &Control,
) -> Result<(), Error> {
    let mut state = Retry {
        backoff: Backoff::default(),
        mark_at: Some(deadline),
    };
    while !control.stopped() {
        state.check_time(control)?;
        let error = match state.attempt(endpoint, clock, control) {
            Ok(()) => break,
            Err(_) if control.stopped() => break,
            Err(e @ (Error::Full | Error::Unsupported)) => return Err(e),
            Err(e) => e,
        };
        state.check_time(control)?;
        let after = state.backoff.next(random)?;
        control.emit(Update::Retry { error, after })?;
        state.wait(Instant::now() + after, control)?;
    }
    Ok(())
}

impl Retry {
    fn attempt(
        &mut self,
        endpoint: &Endpoint,
        clock: &dyn Fn() -> Duration,
        control: &Control,
    ) -> Result<(), Error> {
        let deadline = self
            .mark_at
            .unwrap_or_else(|| Instant::now() + CONNECT_LIMIT);
        let connection = connect_until(endpoint, deadline, Some(control.stop.clone()))?;
        let up = Instant::now();
        let result = pump::drive(connection, clock, control);
        // Short-lived connections must not defeat backoff.
        if up.elapsed() >= STABLE {
            self.backoff = Backoff::default();
        }
        self.mark_at = Some(Instant::now() + CONNECT_LIMIT);
        result
    }

    fn check_time(&mut self, control: &Control) -> Result<(), Error> {
        if self.mark_at.is_some_and(|due| Instant::now() >= due) {
            self.mark_at = None;
            control.emit(Update::Unreachable)?;
        }
        Ok(())
    }

    fn wait(&mut self, end: Instant, control: &Control) -> Result<(), Error> {
        while !control.stopped() && Instant::now() < end {
            self.check_time(control)?;
            let wake = self.mark_at.map_or(end, |due| due.min(end));
            thread::park_timeout(wake.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }
}
