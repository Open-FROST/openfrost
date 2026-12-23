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

// Session access stays on the worker thread. No borrow spans a socket call.
pub(crate) struct Timers<'a> {
    pub(super) session: RefCell<Session>,
    pub(super) clock: &'a dyn Fn() -> Duration,
    pub(super) control: &'a Control,
    pub(super) reply_waiting: Cell<bool>,
    closes: RefCell<VecDeque<Text>>,
    budget: Cell<Option<Budget>>,
}

impl<'a> Timers<'a> {
    pub(crate) fn new(clock: &'a dyn Fn() -> Duration, control: &'a Control) -> Self {
        Self {
            session: RefCell::default(),
            clock,
            control,
            reply_waiting: Cell::new(false),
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
        let start = Instant::now();
        let mut end = start + super::FRAME_LIMIT;
        let wake = super::deadline(self.clock, self.session.borrow().next_deadline(), end);
        if wake <= Instant::now() {
            self.drain(send)?;
            // The caller clock may still be one tick short. Keep the
            // elapsed wake for a nonblocking poll. An automatic CLOSE
            // during expiry used its own budget before this read.
            end = Instant::now() + super::FRAME_LIMIT;
        }
        if self.control.stopped() {
            return Ok(None);
        }
        Ok(Some((end, wake.min(start + idle))))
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
            self.control.expired(timeout, self.reply_waiting.get())?;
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
