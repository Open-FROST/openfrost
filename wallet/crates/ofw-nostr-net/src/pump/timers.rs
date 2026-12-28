use super::{CLOCK_POLL, IDLE_POLL};
use crate::{transport::IoTimer, worker::Control, Error};
use ofw_nostr::{
    session::{Session, Timeout},
    Text,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    io,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
struct Budget {
    start: Duration,
    limit: Duration,
}

// A clock can stand still as one request expires and another becomes next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Tick {
    due: Duration,
    now: Duration,
}

// Session access stays on the worker thread. No borrow spans a socket call.
pub(crate) struct Timers<'a> {
    pub(super) session: RefCell<Session>,
    pub(super) clock: &'a dyn Fn() -> Duration,
    pub(super) control: &'a Control,
    closes: RefCell<VecDeque<Text>>,
    budget: Cell<Option<Budget>>,
}

impl<'a> Timers<'a> {
    pub(crate) fn new(clock: &'a dyn Fn() -> Duration, control: &'a Control) -> Self {
        Self {
            session: RefCell::default(),
            clock,
            control,
            closes: RefCell::default(),
            budget: Cell::new(None),
        }
    }

    // Only the first byte waits for a session timer. A record, frame
    // or automatic pong in progress has the full transport deadline.
    pub(super) fn read_window(
        &self,
        idle: Duration,
        send: impl FnMut(&Text, Instant) -> Result<(), Error>,
    ) -> Result<Option<(Instant, Instant)>, Error> {
        let mut start = Instant::now();
        let mut end = start + super::FRAME_LIMIT;
        let due = self.session.borrow().next_deadline();
        let mut wake = super::deadline(self.clock, due, end);
        if wake <= Instant::now() {
            self.drain(send)?;
            // CLOSE has its own budget. Keep an immediate probe only if
            // the same request is still waiting for a coarse clock tick.
            start = Instant::now();
            end = start + super::FRAME_LIMIT;
            let next = self.session.borrow().next_deadline();
            if next != due {
                wake = super::deadline(self.clock, next, end);
            }
        }
        if self.control.stopped() || self.control.holding() {
            return Ok(None);
        }
        Ok(Some((end, wake.min(start + idle))))
    }

    pub(super) fn idle_tick(&self) -> Option<Tick> {
        let due = self.session.borrow().next_deadline()?;
        Some(Tick {
            due,
            now: (self.clock)(),
        })
    }

    pub(super) fn stalled(&self, tick: Tick) -> bool {
        self.idle_tick() == Some(tick)
    }

    pub(super) fn wait_for_space(
        &self,
        previous: &mut Option<(Tick, Instant)>,
        instant: impl Fn() -> Instant,
        send: impl FnMut(&Text, Instant) -> Result<(), Error>,
    ) -> Result<Duration, Error> {
        self.drain(send)?;
        let start = instant();
        let Some(tick) = self.idle_tick() else {
            *previous = None;
            return Ok(IDLE_POLL);
        };
        let wake = start + tick.due.saturating_sub(tick.now).min(IDLE_POLL);
        let now = instant();
        let stalled = previous
            .replace((tick, wake))
            .is_some_and(|(last, end)| last == tick && end <= now);
        let wait = wake.saturating_duration_since(now);
        // A dequeue can wake us early. Only a completed wait gives
        // evidence that the session clock is too coarse for this timer.
        if tick.now < tick.due && (stalled || (wait.is_zero() && self.stalled(tick))) {
            return Ok(wait.max(CLOCK_POLL));
        }
        Ok(wait)
    }

    pub(super) fn shutdown(
        &self,
        close: impl FnOnce(Instant) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.bounded(super::CLOSE_LIMIT, |_, end| close(end))
    }

    // Take the transport cap before sampling the caller. Both limits
    // remain in force across partial writes, flushes and TLS shutdown.
    fn bounded(
        &self,
        limit: Duration,
        op: impl FnOnce(Duration, Instant) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let end = Instant::now() + limit;
        let start = (self.clock)();
        self.budget.set(Some(Budget { start, limit }));
        let result = op(start, end);
        self.budget.set(None);
        result
    }

    fn left(&self, now: Duration) -> io::Result<Duration> {
        let Some(budget) = self.budget.get() else {
            return Ok(Duration::MAX);
        };
        let elapsed = now.saturating_sub(budget.start);
        if elapsed >= budget.limit {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(budget.limit - elapsed)
    }

    pub(super) fn take_close(&self) -> Option<Text> {
        self.closes.borrow_mut().pop_front()
    }

    // One expiry pass only shrinks the session. Requests that fall due
    // during a CLOSE join this batch under its original deadline.
    pub(super) fn drain(
        &self,
        mut send: impl FnMut(&Text, Instant) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.bounded(super::FRAME_LIMIT, |mut now, end| {
            while !self.control.stopped() {
                self.retire(now)?;
                let Some(close) = self.take_close() else {
                    break;
                };
                self.left(now)?;
                send(&close, end)?;
                now = (self.clock)();
            }
            Ok(())
        })
    }

    pub(super) fn retire(&self, now: Duration) -> Result<(), Error> {
        for timeout in self.session.borrow_mut().tick(now) {
            if let Timeout::Subscription(_, close) = &timeout {
                // Never interleave another frame with a partial write. Each
                // deferred CLOSE replaces one of the bounded session entries.
                self.closes.borrow_mut().push_back(close.as_str().into());
            }
            self.control.queue(crate::Update::Expired(timeout))?;
        }
        Ok(())
    }
}

impl IoTimer for &Timers<'_> {
    fn wait(&self) -> io::Result<Duration> {
        let pending = !self.control.stopped() && self.session.borrow().next_deadline().is_some();
        if !pending && self.budget.get().is_none() {
            return Ok(Duration::MAX);
        }
        let now = (self.clock)();
        if !pending {
            return self.left(now);
        }
        self.retire(now).map_err(|_| io::ErrorKind::BrokenPipe)?;
        let next = self.session.borrow().next_deadline();
        let slice = next.map_or(Duration::MAX, |due| due.saturating_sub(now));
        Ok(slice.min(self.left(now)?))
    }
}
