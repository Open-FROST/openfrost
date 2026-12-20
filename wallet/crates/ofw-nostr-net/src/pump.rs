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
fn deadline(
    clock: &dyn Fn() -> Duration,
    session: &Session,
    command: Option<Duration>,
    cap: Instant,
) -> Instant {
    let due = session.next_deadline().into_iter().chain(command).min();
    let Some(due) = due else { return cap };
    let anchor = Instant::now();
    let left = due.saturating_sub(clock()).min(FRAME_LIMIT);
    cap.min(anchor + left)
}

fn expired<'a>(
    session: &'a mut Session,
    clock: &'a dyn Fn() -> Duration,
) -> impl Iterator<Item = (Timeout, Instant)> + 'a {
    // A slow relay gets one write budget across the whole batch.
    let mut end = Instant::now() + FRAME_LIMIT;
    session.tick(clock()).into_iter().map(move |timeout| {
        if matches!(timeout, Timeout::Subscription(..)) {
            end = deadline(clock, session, None, end);
        }
        (timeout, end)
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
        let end = deadline(
            self.clock,
            &self.session,
            None,
            Instant::now() + CLOSE_LIMIT,
        );
        let _ = self.connection.close(end);
        Ok(())
    }

    fn step(&mut self) -> Result<(), Error> {
        self.expire()?;
        // Give both directions a turn even under continuous traffic.
        let Ok(cmd) = self.commands.try_recv() else {
            return self.incoming(IDLE_POLL);
        };
        if !self.session.redundant_close(&cmd.request) {
            let frame = self
                .session
                .send_prepared(cmd.request, cmd.due, MAX_PENDING)
                .map_err(Error::Protocol)?;
            let until = deadline(
                self.clock,
                &self.session,
                Some(cmd.due),
                Instant::now() + FRAME_LIMIT,
            );
            self.connection.send(&frame, until)?;
        }
        self.incoming(Duration::ZERO)
    }

    fn incoming(&mut self, idle: Duration) -> Result<(), Error> {
        let start = Instant::now();
        let end = deadline(self.clock, &self.session, None, start + FRAME_LIMIT);
        if end <= Instant::now() {
            return self.expire();
        }
        let frame = self.connection.poll(end, start + idle)?;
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
        for (timeout, end) in expired(&mut self.session, self.clock) {
            if self.control.stopped() {
                break;
            }
            if let Timeout::Subscription(_, close) = &timeout {
                self.connection.send(close, end)?;
            }
            self.control.emit(Update::Expired(timeout))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
