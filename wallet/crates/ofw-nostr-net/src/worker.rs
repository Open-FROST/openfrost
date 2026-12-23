//! The command queue belongs to exactly one connection. A reconnect
//! cannot resend an old publication or deliver a reply into the old session.
use crate::{pump, Endpoint, Error};
use ofw_nostr::{
    relay::{Client, Relay},
    session::{Prepared, Timeout},
};
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Each direction can hold this many messages per relay.
pub const QUEUE_SIZE: usize = 16;
const QUEUE_POLL: Duration = Duration::from_millis(25);

pub(crate) struct Command {
    pub(crate) request: Prepared,
    pub(crate) due: Duration,
}

/// A sender for the current connection only.
pub struct Link(pub(crate) SyncSender<Command>);

impl Link {
    /// Queue a request without blocking. Supply the absolute reply deadline.
    /// CLOSE has no reply deadline. A stale request expires without a write.
    /// A successful enqueue does not imply delivery. Settle outstanding work on disconnect.
    pub fn send(&self, message: Client<'_>, due: Duration) -> Result<(), Error> {
        let request = Prepared::new(message).map_err(Error::Protocol)?;
        enqueue(&self.0, Command { request, due })
    }
}

fn enqueue<T>(tx: &SyncSender<T>, value: T) -> Result<(), Error> {
    tx.try_send(value).map_err(|e| match e {
        TrySendError::Full(_) => Error::Full,
        TrySendError::Disconnected(_) => Error::Closed,
    })
}

/// A change on a single relay, in connection order.
pub enum Update {
    /// The server completed the upgrade. Use this link for new requests.
    Connected(Link),
    /// The session accepted a reply, notice or challenge.
    Reply(Relay),
    /// The worker sends any necessary subscription CLOSE itself.
    /// Check [`Worker::dropped_expiries`] for missed notices.
    Expired(Timeout),
    /// A pool attempt ended. Retire any outstanding work on the previous link.
    Retry {
        /// The cause of this disconnect or failed attempt.
        error: Error,
        /// Time until the next attempt, including jitter.
        after: Duration,
    },
    /// The pool has had no connection for two seconds. Apply the history
    /// read's own clock to connecting peers. A lost active query still failed.
    Unreachable,
}

pub(crate) struct Control {
    pub(crate) stop: Arc<AtomicBool>,
    tx: SyncSender<Update>,
    disconnected: Cell<Option<Instant>>,
    dropped: Arc<AtomicUsize>,
}

impl Control {
    pub(crate) fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    // The socket can fail before the caller makes room for an accepted reply.
    pub(crate) fn disconnect_time(&self, returned: Instant) -> Instant {
        self.disconnected.take().unwrap_or(returned)
    }

    pub(crate) fn emit(&self, event: Update) -> Result<(), Error> {
        self.deliver(event, || Ok(QUEUE_POLL))
    }

    // Keep one reliable update in hand until the caller drains a slot.
    // A dequeue or stop wakes this thread. The timeout also lets the
    // pump service timers when the caller has paused. After a failed
    // CLOSE, keep the reply but stop using the socket.
    pub(crate) fn deliver(
        &self,
        mut event: Update,
        mut waiting: impl FnMut() -> Result<Duration, Error>,
    ) -> Result<(), Error> {
        let mut outcome = Ok(());
        while !self.stopped() {
            event = match self.tx.try_send(event) {
                Ok(()) => return outcome,
                Err(TrySendError::Full(event)) => event,
                Err(TrySendError::Disconnected(_)) => return Err(Error::Closed),
            };
            let wait = if outcome.is_err() {
                QUEUE_POLL
            } else {
                waiting().unwrap_or_else(|error| {
                    self.disconnected.set(Some(Instant::now()));
                    outcome = Err(error);
                    QUEUE_POLL
                })
            };
            if !self.stopped() {
                thread::park_timeout(wait);
            }
        }
        match outcome {
            Err(Error::Entropy) => Err(Error::Entropy),
            _ => Ok(()),
        }
    }

    pub(crate) fn expired(&self, timeout: Timeout, reply_waiting: bool) -> Result<(), Error> {
        // A later expiry must not overtake the reply waiting for space.
        if !reply_waiting {
            match enqueue(&self.tx, Update::Expired(timeout)) {
                Err(Error::Full) => (),
                other => return other,
            }
        }
        // The worker thread is the only writer.
        let count = self.dropped.load(Ordering::Relaxed);
        self.dropped
            .store(count.saturating_add(1), Ordering::Release);
        Ok(())
    }
}

/// One relay thread with bounded command and event channels.
/// Dropping the worker signals shutdown and joins the thread.
pub struct Worker {
    updates: Receiver<Update>,
    dropped: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    task: Option<JoinHandle<Result<(), Error>>>,
}

fn connection_task<T>(run: impl FnOnce(Instant) -> T) -> impl FnOnce() -> T {
    // Queueing the thread must not use up the first connection window.
    move || run(Instant::now() + crate::CONNECT_LIMIT)
}

impl Worker {
    /// Connect once. Supply a fast monotonic clock on the session time scale.
    pub fn start(
        endpoint: Endpoint,
        clock: impl Fn() -> Duration + Send + 'static,
    ) -> Result<Self, Error> {
        Self::spawn(move |control, deadline| pump::run(&endpoint, deadline, &clock, &control))
    }

    pub(crate) fn spawn(
        run: impl FnOnce(Control, Instant) -> Result<(), Error> + Send + 'static,
    ) -> Result<Self, Error> {
        let (tx, updates) = mpsc::sync_channel(QUEUE_SIZE);
        let stop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicUsize::new(0));
        let control = Control {
            tx,
            disconnected: Cell::new(None),
            dropped: dropped.clone(),
            stop: stop.clone(),
        };
        let start = connection_task(move |deadline| run(control, deadline));
        let task = thread::Builder::new().spawn(start)?;
        Ok(Self {
            updates,
            dropped,
            stop,
            task: Some(task),
        })
    }

    /// Wait for one update. A wait timeout returns `None`. A terminal error
    /// follows the last queued event and invalidates all outstanding work.
    pub fn recv_timeout(&mut self, wait: Duration) -> Result<Option<Update>, Error> {
        match self.updates.recv_timeout(wait) {
            Ok(item) => {
                self.wake();
                Ok(Some(item))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.join()?;
                Err(Error::Closed)
            }
        }
    }

    /// Total missed expiry notices across this worker's connections, saturating
    /// at usize::MAX. If it rises, reconcile pending requests by their deadlines.
    pub fn dropped_expiries(&self) -> usize {
        self.dropped.load(Ordering::Acquire)
    }

    /// Ask the worker to stop without waiting for its thread.
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.wake();
    }

    fn wake(&self) {
        if let Some(task) = &self.task {
            task.thread().unpark();
        }
    }

    /// Signal shutdown and wait for the worker to exit.
    pub fn stop(mut self) -> Result<(), Error> {
        self.request_stop();
        self.join()
    }

    fn join(&mut self) -> Result<(), Error> {
        if let Some(task) = self.task.take() {
            return task.join().map_err(|_| Error::Worker)?;
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.request_stop();
        let _ = self.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_connect_window_starts_when_the_task_runs() {
        let task = connection_task(|deadline| deadline);
        thread::sleep(Duration::from_millis(5));
        let start = Instant::now();
        let deadline = task();
        assert!(deadline >= start + crate::CONNECT_LIMIT);
        assert!(deadline <= Instant::now() + crate::CONNECT_LIMIT);
    }
}

#[cfg(test)]
mod delivery;
