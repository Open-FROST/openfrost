//! Timing-aware in-memory TOFU pin store helper for deadline integration tests.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::thread;
use std::time::{Duration, Instant};

use ofw_tls::{CertPin, MemoryPinStore, PinStore, PinTarget};

/// `sleep_until` sleeps until monotonic time reaches or passes `deadline`.
pub fn sleep_until(deadline: Instant) {
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if remaining.is_zero() {
            break;
        }
        thread::sleep(remaining);
    }
}

/// `SlowPinStore` records lookup timestamps and injects deadline delays in TOFU tests.
#[derive(Default)]
pub struct SlowPinStore {
    inner: MemoryPinStore,
    get_delay: Duration,
    record_past_get: Option<Duration>,
    last_get_at: Cell<Option<Instant>>,
    get_calls: Cell<usize>,
    record_calls: usize,
}

impl SlowPinStore {
    /// `new` creates a recording store with zero injected delays.
    pub fn new() -> Self {
        Self::default()
    }

    /// `set_get_delay` sets how long `get_pin` waits after it records its start timestamp.
    pub fn set_get_delay(&mut self, delay: Duration) {
        self.get_delay = delay;
    }

    /// `set_record_past_get` makes `record_first_use` wait until `offset` past the latest lookup.
    pub fn set_record_past_get(&mut self, offset: Option<Duration>) {
        self.record_past_get = offset;
    }

    /// `last_get_at` returns the timestamp when `get_pin` last started.
    pub fn last_get_at(&self) -> Option<Instant> {
        self.last_get_at.get()
    }

    /// `get_calls` returns the count of `get_pin` calls.
    pub fn get_calls(&self) -> usize {
        self.get_calls.get()
    }

    /// `record_calls` returns the count of `record_first_use` calls.
    pub fn record_calls(&self) -> usize {
        self.record_calls
    }
}

impl PinStore for SlowPinStore {
    fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String> {
        let started = Instant::now();
        self.last_get_at.set(Some(started));
        self.get_calls.set(self.get_calls.get() + 1);
        if !self.get_delay.is_zero() {
            sleep_until(started + self.get_delay);
        }
        self.inner.get_pin(target)
    }

    fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String> {
        self.record_calls += 1;
        if let Some(offset) = self.record_past_get {
            let base = self
                .last_get_at
                .get()
                .expect("get_pin must run before record_first_use");
            sleep_until(base + offset);
        }
        self.inner.record_first_use(target, pin)
    }
}
