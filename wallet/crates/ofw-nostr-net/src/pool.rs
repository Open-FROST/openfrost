//! Each relay owns its connection, session, queues and retry timer.
use crate::{retry, Endpoint, Error, Worker, CONNECT_LIMIT};
use std::{
    io,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Maximum number of threads and queue pairs per pool.
pub const MAX_RELAYS: usize = 16;

/// A fixed set of independently reconnecting workers, indexed in endpoint order.
pub struct Pool {
    workers: Vec<Worker>,
}

impl Pool {
    /// Start one thread per endpoint. The clock and random source must return promptly.
    /// Each successful random draw must fill the entire slice.
    pub fn start(
        endpoints: Vec<Endpoint>,
        clock: impl Fn() -> Duration + Send + Sync + 'static,
        random: impl FnMut(&mut [u8]) -> io::Result<()> + Send + 'static,
    ) -> Result<Self, Error> {
        if endpoints.len() > MAX_RELAYS {
            return Err(Error::TooManyRelays);
        }
        let mut pool = Self {
            workers: Vec::with_capacity(endpoints.len()),
        };
        let clock = Arc::new(clock);
        let random = Arc::new(Mutex::new(random));
        let deadline = Instant::now() + CONNECT_LIMIT;
        for endpoint in endpoints {
            let clock = clock.clone();
            let random = random.clone();
            pool.workers.push(Worker::spawn(move |control| {
                // Serialize only the draw. No network operation holds this lock.
                let mut draw = |buf: &mut [u8]| {
                    let mut fill = random.lock().map_err(|_| io::ErrorKind::Other)?;
                    fill(buf)
                };
                retry::run(&endpoint, deadline, &*clock, &mut draw, &control)
            })?);
        }
        Ok(pool)
    }

    /// Access this relay's event queue by its zero-based endpoint index.
    pub fn worker(&mut self, index: usize) -> Option<&mut Worker> {
        self.workers.get_mut(index)
    }

    /// Signal all threads before joining any of them.
    pub fn request_stop(&self) {
        for worker in &self.workers {
            worker.request_stop();
        }
    }

    /// Join every worker, returning the first unobserved terminal error.
    pub fn stop(mut self) -> Result<(), Error> {
        self.request_stop();
        let mut result = Ok(());
        for worker in self.workers.drain(..) {
            result = result.and(worker.stop());
        }
        result
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.request_stop();
    }
}
