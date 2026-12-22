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
    while !control.stopped() && state.check_time(control)? {
        let error = match state.attempt(endpoint, clock, control) {
            Ok(()) => break,
            Err(_) if control.stopped() => break,
            Err(Error::Unsupported) => return Err(Error::Unsupported),
            Err(e) => e,
        };
        if !state.check_time(control)? {
            break;
        }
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
        let timers = pump::Timers::new(clock, control);
        let connection = connect_until(endpoint, deadline, Some(control.stop.clone()), &timers)?;
        let up = Instant::now();
        let result = pump::drive(connection, &timers);
        // Short-lived connections must not defeat backoff.
        if up.elapsed() >= STABLE {
            self.backoff = Backoff::default();
        }
        self.mark_at = Some(Instant::now() + CONNECT_LIMIT);
        result
    }

    // A full queue can consume the stop wakeup during delivery. Check
    // again before starting another attempt, drawing jitter or parking.
    fn check_time(&mut self, control: &Control) -> Result<bool, Error> {
        if self.mark_at.is_some_and(|due| Instant::now() >= due) {
            self.mark_at = None;
            control.emit(Update::Unreachable)?;
        }
        Ok(!control.stopped())
    }

    fn wait(&mut self, end: Instant, control: &Control) -> Result<(), Error> {
        while !control.stopped() && Instant::now() < end {
            if !self.check_time(control)? {
                break;
            }
            let wake = self.mark_at.map_or(end, |due| due.min(end));
            thread::park_timeout(wake.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }
}

#[test]
fn stopping_during_a_blocked_unreachable_update_interrupts_backoff() {
    use crate::{Worker, QUEUE_SIZE};
    use std::sync::mpsc;
    const BACKOFF: Duration = Duration::from_secs(2);
    const SETTLE: Duration = Duration::from_millis(75);
    const STOP_LIMIT: Duration = Duration::from_millis(500);
    let (tx, rx) = mpsc::sync_channel(0);
    let worker = Worker::spawn(move |control, _| {
        for _ in 0..QUEUE_SIZE {
            control.emit(Update::Unreachable)?;
        }
        let mut state = Retry {
            backoff: Backoff::default(),
            mark_at: Some(Instant::now()),
        };
        tx.send(()).unwrap();
        state.wait(Instant::now() + BACKOFF, &control)
    })
    .unwrap();
    rx.recv_timeout(BACKOFF).unwrap();
    // Leave the queue full while the worker tries the next update.
    thread::sleep(SETTLE);
    let start = Instant::now();
    worker.stop().unwrap();
    assert!(start.elapsed() < STOP_LIMIT, "{:?}", start.elapsed());
}
