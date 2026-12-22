use crate::{transport::WriteTimer, worker::Control, Error};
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

// Session access stays on the worker thread. No borrow spans a socket call.
pub(crate) struct Timers<'a> {
    pub(super) session: RefCell<Session>,
    pub(super) clock: &'a dyn Fn() -> Duration,
    pub(super) control: &'a Control,
    pub(super) reply_waiting: Cell<bool>,
    closes: RefCell<VecDeque<Text>>,
}

impl<'a> Timers<'a> {
    pub(crate) fn new(clock: &'a dyn Fn() -> Duration, control: &'a Control) -> Self {
        Self {
            session: RefCell::default(),
            clock,
            control,
            reply_waiting: Cell::new(false),
            closes: RefCell::default(),
        }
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
        let end = Instant::now() + super::FRAME_LIMIT;
        while !self.control.stopped() {
            self.retire((self.clock)())?;
            let Some(close) = self.take_close() else {
                break;
            };
            send(&close, end)?;
        }
        Ok(())
    }

    fn retire(&self, now: Duration) -> Result<(), Error> {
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

impl WriteTimer for &Timers<'_> {
    fn wait(&self) -> io::Result<Duration> {
        if self.control.stopped() || self.session.borrow().next_deadline().is_none() {
            return Ok(Duration::MAX);
        }
        let now = (self.clock)();
        self.retire(now).map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(self
            .session
            .borrow()
            .next_deadline()
            .map_or(Duration::MAX, |due| due.saturating_sub(now)))
    }
}
