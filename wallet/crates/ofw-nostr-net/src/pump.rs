//! Drive one connection. Check timers before accepting any reply, even
//! when the last byte of the message arrived exactly at the deadline.
use crate::{
    connection::connect_until,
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
const CLOSE_LIMIT: Duration = Duration::from_millis(200);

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
        let _ = self.connection.close(Instant::now() + CLOSE_LIMIT);
        Ok(())
    }

    fn step(&mut self) -> Result<(), Error> {
        self.expire()?;
        // Give both directions a turn even under continuous traffic.
        if let Ok(cmd) = self.commands.try_recv() {
            if self.session.redundant_close(&cmd.request) {
                return self.incoming();
            }
            let frame = self
                .session
                .send_prepared(cmd.request, cmd.due, MAX_PENDING)
                .map_err(Error::Protocol)?;
            let now = (self.clock)();
            if now >= cmd.due {
                return Err(Error::TimedOut);
            }
            let until = Instant::now() + FRAME_LIMIT.min(cmd.due - now);
            self.connection.send(&frame, until)?;
        }
        self.incoming()
    }

    fn incoming(&mut self) -> Result<(), Error> {
        let now = (self.clock)();
        let budget = self
            .session
            .next_deadline()
            .map_or(FRAME_LIMIT, |due| due.saturating_sub(now).min(FRAME_LIMIT));
        if budget.is_zero() {
            return self.expire();
        }
        let start = Instant::now();
        let frame = self.connection.poll(start + budget, start + IDLE_POLL)?;
        self.expire()?;
        let Some(frame) = frame else {
            return Ok(());
        };
        match self.session.receive(frame.as_bytes()) {
            Ok(reply) => self.control.emit(Update::Reply(reply)),
            Err(WireError::Unexpected) => Ok(()),
            Err(e) => Err(Error::Protocol(e)),
        }
    }

    fn expire(&mut self) -> Result<(), Error> {
        for timeout in self.session.tick((self.clock)()) {
            if self.control.stopped() {
                break;
            }
            if let Timeout::Subscription(_, close) = &timeout {
                self.connection.send(close, Instant::now() + FRAME_LIMIT)?;
            }
            self.control.emit(Update::Expired(timeout))?;
        }
        Ok(())
    }
}
