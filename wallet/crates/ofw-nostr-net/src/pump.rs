//! Drive one connection. Check timers before accepting any reply, even
//! when the last byte of the message arrived exactly at the deadline.
use crate::{
    connection::{connect_until, Socket, CLOSE_LIMIT},
    worker::{Command, Control},
    Endpoint, Error, Link, Update, QUEUE_SIZE,
};
use ofw_nostr::{
    session::{Session, Timeout},
    Error as WireError,
};
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

/// The cap counts live subscriptions, pending queries and pending publications.
pub const MAX_PENDING: usize = 64;
const IDLE_POLL: Duration = Duration::from_millis(25);
const CLOCK_POLL: Duration = Duration::from_millis(1);
const FRAME_LIMIT: Duration = Duration::from_secs(2);

// Sample the transport clock first. A slow callback or a scheduling delay
// can shorten the budget but must never move the deadline into the future.
fn deadline(clock: &dyn Fn() -> Duration, due: Option<Duration>, cap: Instant) -> Instant {
    let Some(due) = due else { return cap };
    let anchor = Instant::now();
    let left = due.saturating_sub(clock()).min(FRAME_LIMIT);
    cap.min(anchor + left)
}

// Sample once for both checks. If an earlier request is due, retire it
// before starting the new write's budget.
fn write_window(clock: &dyn Fn() -> Duration, session: &Session) -> Option<(Duration, Instant)> {
    let anchor = Instant::now();
    let now = clock();
    if session.next_deadline().is_some_and(|when| when <= now) {
        return None;
    }
    Some((now, anchor + FRAME_LIMIT))
}

enum Dispatch {
    Write(ofw_nostr::Text),
    Expired(Timeout),
}

fn dispatch(session: &mut Session, cmd: Command, now: Duration) -> Result<Dispatch, Error> {
    if cmd.due <= now {
        if let Some(timeout) = session
            .unsent_timeout(&cmd.request)
            .map_err(Error::Protocol)?
        {
            return Ok(Dispatch::Expired(timeout));
        }
    }
    session
        .send_prepared(cmd.request, cmd.due, MAX_PENDING)
        .map(Dispatch::Write)
        .map_err(Error::Protocol)
}

struct Pump<'a> {
    connection: Socket<&'a Timers<'a>>,
    timers: &'a Timers<'a>,
    commands: Receiver<Command>,
    idle_tick: Option<Duration>,
}

pub(crate) fn run(
    endpoint: &Endpoint,
    deadline: Instant,
    clock: &dyn Fn() -> Duration,
    control: &Control,
) -> Result<(), Error> {
    if control.stopped() {
        return Ok(());
    }
    let timers = Timers::new(clock, control);
    let result = connect_until(endpoint, deadline, Some(control.stop.clone()), &timers);
    if control.stopped() && !matches!(result, Err(Error::Entropy)) {
        return Ok(());
    }
    let connection = result?;
    drive(connection, &timers)
}

pub(crate) fn drive<'a>(
    connection: Socket<&'a Timers<'a>>,
    timers: &'a Timers<'a>,
) -> Result<(), Error> {
    let control = timers.control;
    if control.stopped() {
        return Ok(());
    }
    let (tx, commands) = mpsc::sync_channel(QUEUE_SIZE);
    control.emit(Update::Connected(Link(tx)))?;
    Pump {
        connection,
        timers,
        commands,
        idle_tick: None,
    }
    .drive()
}

fn pause_for_command(
    receive: impl FnOnce(Duration) -> Result<Command, mpsc::RecvTimeoutError>,
    park: impl FnOnce(Duration),
) -> Option<Command> {
    let end = Instant::now() + CLOCK_POLL;
    match receive(end.saturating_duration_since(Instant::now())) {
        Ok(cmd) => Some(cmd),
        Err(mpsc::RecvTimeoutError::Timeout) => None,
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            // Dropping the last link can wake a receive already in progress.
            park(end.saturating_duration_since(Instant::now()));
            None
        }
    }
}

impl Pump<'_> {
    fn drive(mut self) -> Result<(), Error> {
        while !self.timers.control.stopped() {
            let result = self.step();
            self.timers
                .finish_step(result, |close, end| self.connection.send(close, end))?;
        }
        // The session is being discarded. Its timers cannot prevent a
        // normal WebSocket close and the TLS alert on a usable socket.
        match self.timers.shutdown(|end| self.connection.close(end)) {
            Err(Error::Entropy) => Err(Error::Entropy),
            _ => Ok(()),
        }
    }

    fn step(&mut self) -> Result<(), Error> {
        self.expire()?;
        if self.timers.control.holding() {
            return Ok(());
        }
        // Give both directions a turn even under continuous traffic.
        let Some(cmd) = self.next_command() else {
            return self.incoming(IDLE_POLL);
        };
        self.outgoing(cmd)?;
        if self.timers.control.holding() {
            return Ok(());
        }
        self.incoming(Duration::ZERO)
    }

    fn next_command(&mut self) -> Option<Command> {
        let stalled = self
            .idle_tick
            .take()
            .is_some_and(|tick| tick == (self.timers.clock)());
        if !stalled {
            return self.commands.try_recv().ok();
        }
        // An elapsed wake still gets an immediate readiness check. Only
        // a quiet relay and an unchanged clock need a pause before retry.
        pause_for_command(
            |wait| self.commands.recv_timeout(wait),
            std::thread::park_timeout,
        )
    }

    fn outgoing(&mut self, cmd: Command) -> Result<(), Error> {
        let (now, end) = loop {
            if self.timers.control.stopped()
                || self.timers.session.borrow().redundant_close(&cmd.request)
            {
                return Ok(());
            }
            if let Some(window) = write_window(self.timers.clock, &self.timers.session.borrow()) {
                break window;
            }
            self.expire()?;
        };
        let action = dispatch(&mut self.timers.session.borrow_mut(), cmd, now)?;
        match action {
            Dispatch::Write(frame) => self.connection.send(&frame, end)?,
            Dispatch::Expired(timeout) => self.timers.control.queue(Update::Expired(timeout))?,
        }
        self.expire()
    }

    fn incoming(&mut self, idle: Duration) -> Result<(), Error> {
        let window = self
            .timers
            .read_window(idle, |close, end| self.connection.send(close, end))?;
        let Some((end, wake)) = window else {
            return Ok(());
        };
        let tick = (!idle.is_zero() && wake <= Instant::now()).then(|| (self.timers.clock)());
        let poll = self.connection.poll(end, wake)?;
        if poll.empty {
            self.idle_tick = tick;
        }
        self.timers
            .complete(poll.frame, |close, end| self.connection.send(close, end))
    }

    fn expire(&mut self) -> Result<(), Error> {
        self.timers
            .drain(|close, end| self.connection.send(close, end))
    }
}

impl Timers<'_> {
    pub(crate) fn finish_step(
        &self,
        result: Result<(), Error>,
        mut send: impl FnMut(&ofw_nostr::Text, Instant) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.control.deliver(self.check_failure(result), || {
            self.check_failure(self.wait_for_space(&mut send))
        })
    }

    fn check_failure<T>(&self, result: Result<T, Error>) -> Result<T, Error> {
        if result.is_err() && !self.control.stopped() {
            // TLS or framing can end a poll without another socket callback.
            // Keep the original failure even if the receiver has gone away.
            let _ = self.retire((self.clock)());
        }
        result
    }

    fn complete(
        &self,
        frame: Option<ofw_nostr::Text>,
        send: impl FnMut(&ofw_nostr::Text, Instant) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if let Some(frame) = frame {
            // Match the completed message before any deferred CLOSE can fail.
            self.retire((self.clock)())?;
            let result = self.session.borrow_mut().receive(frame.as_bytes());
            match result {
                Ok(reply) => self.control.queue(Update::Reply(reply))?,
                Err(WireError::Unexpected) => (),
                Err(e) => return Err(Error::Protocol(e)),
            }
        }
        self.drain(send)
    }

    fn wait_for_space(
        &self,
        send: impl FnMut(&ofw_nostr::Text, Instant) -> Result<(), Error>,
    ) -> Result<Duration, Error> {
        self.drain(send)?;
        let cap = Instant::now() + IDLE_POLL;
        let due = self.session.borrow().next_deadline();
        let wake = deadline(self.clock, due, cap);
        let wait = wake.saturating_duration_since(Instant::now());
        // Delivery also parks on a transport wake. A dequeue still wakes it early.
        if wait.is_zero() && due.is_some_and(|when| (self.clock)() < when) {
            return Ok(CLOCK_POLL);
        }
        Ok(wait)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod writes;

mod timers;
pub(crate) use timers::Timers;

#[cfg(test)]
mod budgets;

#[cfg(test)]
mod failures;

#[cfg(test)]
mod commands;
