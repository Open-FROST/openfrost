//! Drive one connection. Check timers before accepting any reply, even
//! when the last byte of the message arrived exactly at the deadline.
use crate::{
    connection::{connect_until, CLOSE_LIMIT},
    worker::{Command, Control},
    Connection, Endpoint, Error, Link, Update, QUEUE_SIZE,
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

fn expired<'a>(
    session: &'a mut Session,
    clock: &'a dyn Fn() -> Duration,
) -> impl Iterator<Item = (Timeout, Instant)> + 'a {
    // The session only shrinks during this pass. Newly due work joins
    // the tail, and all automatic CLOSEs share one fixed write budget.
    let end = Instant::now() + FRAME_LIMIT;
    let mut pending = std::collections::VecDeque::new();
    std::iter::from_fn(move || {
        pending.extend(session.tick(clock()));
        pending.pop_front().map(|timeout| (timeout, end))
    })
}

struct Pump<'a> {
    connection: Connection,
    session: Session,
    clock: &'a dyn Fn() -> Duration,
    control: &'a Control,
    commands: Receiver<Command>,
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
    let result = connect_until(endpoint, deadline, Some(control.stop.clone()));
    if control.stopped() {
        return Ok(());
    }
    drive(result?, clock, control)
}

pub(crate) fn drive(
    connection: Connection,
    clock: &dyn Fn() -> Duration,
    control: &Control,
) -> Result<(), Error> {
    if control.stopped() {
        return Ok(());
    }
    let (tx, commands) = mpsc::sync_channel(QUEUE_SIZE);
    control.emit(Update::Connected(Link(tx)))?;
    Pump {
        connection,
        session: Session::default(),
        clock,
        control,
        commands,
    }
    .drive()
}

impl Pump<'_> {
    fn drive(mut self) -> Result<(), Error> {
        while !self.control.stopped() {
            if let Err(error) = self.step() {
                if self.control.stopped() {
                    break;
                }
                return Err(error);
            }
        }
        // The session is being discarded. Its timers cannot prevent a
        // normal WebSocket close and the TLS alert on a usable socket.
        let _ = self.connection.close(Instant::now() + CLOSE_LIMIT);
        Ok(())
    }

    fn step(&mut self) -> Result<(), Error> {
        self.expire()?;
        // Give both directions a turn even under continuous traffic.
        let Ok(cmd) = self.commands.try_recv() else {
            return self.incoming(IDLE_POLL);
        };
        self.outgoing(cmd)?;
        self.incoming(Duration::ZERO)
    }

    fn outgoing(&mut self, cmd: Command) -> Result<(), Error> {
        let (now, end) = loop {
            if self.control.stopped() || self.session.redundant_close(&cmd.request) {
                return Ok(());
            }
            if let Some(window) = write_window(self.clock, &self.session) {
                break window;
            }
            self.expire()?;
        };
        match dispatch(&mut self.session, cmd, now)? {
            Dispatch::Write(frame) => self.connection.send(&frame, end)?,
            Dispatch::Expired(timeout) => self.control.expired(timeout, false)?,
        }
        self.expire()
    }

    fn incoming(&mut self, idle: Duration) -> Result<(), Error> {
        let start = Instant::now();
        let end = start + FRAME_LIMIT;
        let wake = deadline(self.clock, self.session.next_deadline(), end);
        if wake <= Instant::now() {
            return self.expire();
        }
        // Only the first byte waits for a session timer. Once a record
        // or frame starts, the transport uses end, including for pongs.
        let frame = self.connection.poll(end, wake.min(start + idle))?;
        self.expire()?;
        let Some(frame) = frame else {
            return Ok(());
        };
        match self.session.receive(frame.as_bytes()) {
            Ok(reply) => self
                .control
                .deliver(Update::Reply(reply), || self.wait_for_space()),
            Err(WireError::Unexpected) => Ok(()),
            Err(e) => Err(Error::Protocol(e)),
        }
    }

    fn wait_for_space(&mut self) -> Result<Duration, Error> {
        self.drain_due(true)?;
        let cap = Instant::now() + IDLE_POLL;
        let wake = deadline(self.clock, self.session.next_deadline(), cap);
        Ok(wake.saturating_duration_since(Instant::now()))
    }

    fn expire(&mut self) -> Result<(), Error> {
        self.drain_due(false)
    }

    fn drain_due(&mut self, reply_waiting: bool) -> Result<(), Error> {
        for (timeout, end) in expired(&mut self.session, self.clock) {
            if self.control.stopped() {
                break;
            }
            if let Timeout::Subscription(_, close) = &timeout {
                self.connection.send(close, end)?;
            }
            self.control.expired(timeout, reply_waiting)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
