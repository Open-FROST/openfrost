//! This module provides a timing-aware pin store and deadline helpers for Electrum tests.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::io::Read;
use std::net::{SocketAddr, TcpListener};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ofw_electrum::{ElectrumEndpoint, ElectrumStream, ElectrumTlsPolicy, ElectrumTransport};
use ofw_tls::{CertPin, MemoryPinStore, PinKind, PinStore, PinTarget, ServerName};

/// `sleep_until` sleeps until monotonic time reaches or passes `deadline`.
pub fn sleep_until(deadline: Instant) {
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if remaining.is_zero() {
            break;
        }
        thread::sleep(remaining);
    }
}

/// `assert_timeout_window` asserts that `elapsed` falls inside `[min, max)`.
pub fn assert_timeout_window(elapsed: Duration, min: Duration, max: Duration) {
    assert!(
        elapsed >= min,
        "timeout fired too early: {elapsed:?} < {min:?}"
    );
    assert!(
        elapsed < max,
        "timeout waited too long: {elapsed:?} >= {max:?}"
    );
}

/// `assert_socket_timeouts_cleared` checks that a TLS stream cleared both TCP socket timeouts.
pub fn assert_socket_timeouts_cleared(stream: &ElectrumStream) {
    let ElectrumStream::Tls(tls) = stream else {
        panic!("expected TLS stream");
    };
    let tcp = tls.get_ref().get_ref();
    assert_eq!(tcp.read_timeout().unwrap(), None);
    assert_eq!(tcp.write_timeout().unwrap(), None);
}

/// `endpoint` builds a local test endpoint for `electrum.local` at `addr`.
pub fn endpoint(addr: SocketAddr) -> ElectrumEndpoint {
    ElectrumEndpoint {
        addr,
        server_name: ServerName::parse("electrum.local").unwrap(),
        port: addr.port(),
    }
}

/// `tofu_transport` builds a SPKI TOFU TLS transport verified at `now`.
pub fn tofu_transport(store: &mut dyn PinStore, now: u64) -> ElectrumTransport<'_> {
    ElectrumTransport::Tls {
        policy: ElectrumTlsPolicy::Tofu {
            kind: PinKind::SpkiSha256,
            store,
        },
        verify_time_unix: Some(now),
    }
}

/// `spawn_stalled_tls_peer` accepts one socket, reads a ClientHello byte and holds the socket.
pub fn spawn_stalled_tls_peer() -> (
    SocketAddr,
    mpsc::Sender<()>,
    mpsc::Receiver<bool>,
    JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let (hello_tx, hello_rx) = mpsc::channel::<bool>();
    let handle = thread::spawn(move || {
        let Ok((mut tcp, _)) = listener.accept() else {
            return;
        };
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
        let mut first = [0u8; 1];
        let saw_hello = matches!(tcp.read(&mut first), Ok(1) if first[0] == 0x16);
        let _ = hello_tx.send(saw_hello);
        let _ = done_rx.recv_timeout(Duration::from_secs(15));
    });
    (addr, done_tx, hello_rx, handle)
}

/// `spawn_silent_tcp_peer` accepts one socket and holds it silent until signaled or 15 s elapse.
pub fn spawn_silent_tcp_peer() -> (SocketAddr, mpsc::Sender<()>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let handle = thread::spawn(move || {
        let Ok((_tcp, _)) = listener.accept() else {
            return;
        };
        let _ = done_rx.recv_timeout(Duration::from_secs(15));
    });
    (addr, done_tx, handle)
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
