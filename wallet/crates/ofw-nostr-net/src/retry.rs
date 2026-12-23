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
    run_with(deadline, random, control, |state| {
        state.attempt(endpoint, clock, control)
    })
}

fn run_with(
    deadline: Instant,
    random: &mut Random<'_>,
    control: &Control,
    mut attempt: impl FnMut(&mut Retry) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut state = Retry {
        backoff: Backoff::default(),
        mark_at: Some(deadline),
    };
    while !control.stopped() && state.check_time(control)? {
        let error = match attempt(&mut state) {
            Ok(()) => break,
            Err(Error::Entropy) => return Err(Error::Entropy),
            Err(_) if control.stopped() => break,
            Err(Error::Unsupported) => return Err(Error::Unsupported),
            Err(e) => e,
        };
        let after = state.backoff.next(random)?;
        // Invalidate the old link before reporting an overdue outage.
        control.emit(Update::Retry { error, after })?;
        if !state.check_time(control)? {
            break;
        }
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
        self.disconnected(up, Instant::now(), control);
        result
    }

    fn disconnected(&mut self, up: Instant, returned: Instant, control: &Control) {
        let down = control.disconnect_time(returned);
        // Short-lived connections must not defeat backoff.
        if down.duration_since(up) >= STABLE {
            self.backoff = Backoff::default();
        }
        self.mark_at = Some(down + CONNECT_LIMIT);
    }

    // A full queue can consume the stop wakeup during delivery. Check
    // again before starting another attempt or parking.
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

#[test]
fn websocket_entropy_failure_stops_before_jitter_or_retry() {
    let mut worker = crate::Worker::spawn(|control, deadline| {
        run_with(
            deadline,
            &mut |_| panic!("unexpected jitter"),
            &control,
            |_| Err(Error::from(ofw_ws::WsError::Entropy)),
        )
    })
    .unwrap();
    assert_eq!(
        worker.recv_timeout(CONNECT_LIMIT).err(),
        Some(Error::Entropy)
    );
}

#[test]
fn waiting_to_deliver_a_reply_does_not_extend_connection_uptime() {
    use crate::{Worker, QUEUE_SIZE};
    use ofw_nostr::relay::Relay;
    let (failed, seen) = std::sync::mpsc::sync_channel(0);
    let mut worker = Worker::spawn(move |control, _| {
        let up = Instant::now();
        for _ in 0..QUEUE_SIZE {
            control.emit(Update::Unreachable)?;
        }
        control.queue(Update::Reply(Relay::Notice("received".into())))?;
        let result = control.deliver(Ok(()), || {
            failed.send(()).unwrap();
            Err(Error::TimedOut)
        });
        assert_eq!(result, Err(Error::TimedOut));
        check_disconnect(up, &control);
        result
    })
    .unwrap();
    seen.recv_timeout(CONNECT_LIMIT).unwrap();
    let next = |worker: &mut Worker| worker.recv_timeout(CONNECT_LIMIT).unwrap().unwrap();
    for _ in 0..QUEUE_SIZE {
        assert!(matches!(next(&mut worker), Update::Unreachable));
    }
    assert!(matches!(next(&mut worker), Update::Reply(_)));
    assert_eq!(
        worker.recv_timeout(CONNECT_LIMIT).err(),
        Some(Error::TimedOut)
    );
}

#[cfg(test)]
fn check_disconnect(up: Instant, control: &Control) {
    let window = FIRST_MS * 2;
    let mut state = Retry {
        backoff: Backoff(window),
        mark_at: None,
    };
    // The queue drains after both the stability and availability windows.
    let delivered = up + STABLE + CONNECT_LIMIT;
    state.disconnected(up, delivered, control);
    assert_eq!(state.backoff.0, window);
    assert!(state.mark_at.unwrap() < delivered);
}

#[test]
fn retry_invalidates_the_link_before_an_overdue_unreachable() {
    let mut worker = crate::Worker::spawn(|control, deadline| {
        let mut jitter = |buf: &mut [u8]| {
            buf.fill(0);
            Ok(())
        };
        run_with(deadline, &mut jitter, &control, |state| {
            // Delivering the last reply took longer than the outage window.
            state.mark_at = Some(Instant::now());
            Err(Error::Closed)
        })
    })
    .unwrap();
    let first = worker.recv_timeout(CONNECT_LIMIT).unwrap();
    assert!(matches!(
        first,
        Some(Update::Retry {
            error: Error::Closed,
            ..
        })
    ));
    assert!(matches!(
        worker.recv_timeout(CONNECT_LIMIT),
        Ok(Some(Update::Unreachable))
    ));
    worker.stop().unwrap();
}

#[test]
fn stopping_after_a_failed_attempt_skips_jitter() {
    let mut worker = crate::Worker::spawn(|control, deadline| {
        run_with(
            deadline,
            &mut |_| panic!("unexpected jitter"),
            &control,
            |_| {
                control
                    .stop
                    .store(true, std::sync::atomic::Ordering::Release);
                Err(Error::Closed)
            },
        )
    })
    .unwrap();
    assert_eq!(
        worker.recv_timeout(CONNECT_LIMIT).err(),
        Some(Error::Closed)
    );
}
