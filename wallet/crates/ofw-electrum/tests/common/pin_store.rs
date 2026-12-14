//! This module provides a timing-aware pin store and deadline helpers for Electrum tests.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::io::{self, Read};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ofw_electrum::{
    ElectrumClient, ElectrumEndpoint, ElectrumError, ElectrumLimits, ElectrumStream,
    ElectrumTimeouts, ElectrumTlsPolicy, ElectrumTransport,
};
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

/// `connect_tofu` opens a fresh TOFU Electrum TLS session to `addr` using `timeouts`.
pub fn connect_tofu(
    addr: SocketAddr,
    now: u64,
    timeouts: ElectrumTimeouts,
) -> Result<ElectrumClient<ElectrumStream>, ElectrumError> {
    let mut store = MemoryPinStore::new();
    ElectrumClient::connect(
        &endpoint(addr),
        tofu_transport(&mut store, now),
        timeouts,
        ElectrumLimits::default(),
    )
}

/// `StalledPeerOutcome` records what the stalled TLS peer read from the client socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StalledPeerOutcome {
    /// The peer received the TLS ClientHello record header byte `0x16`.
    ClientHello,
    /// The peer observed no client bytes before the socket closed or timed out.
    NoBytes,
    /// The peer received an unexpected first byte instead of `0x16`.
    UnexpectedByte(u8),
}

impl StalledPeerOutcome {
    /// `is_client_hello` reports `ClientHello` vs `NoBytes` and panics on an unexpected byte.
    pub fn is_client_hello(self) -> bool {
        match self {
            Self::ClientHello => true,
            Self::NoBytes => false,
            Self::UnexpectedByte(byte) => {
                panic!("expected TLS ClientHello byte 0x16, got 0x{byte:02x}");
            }
        }
    }
}

fn accept_until_done(
    listener: &TcpListener,
    done_rx: &mpsc::Receiver<()>,
) -> Option<(TcpStream, bool)> {
    listener.set_nonblocking(true).ok()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let done = !matches!(done_rx.try_recv(), Err(mpsc::TryRecvError::Empty));
        let expired = Instant::now() >= deadline;
        match listener.accept() {
            Ok((tcp, _)) => {
                tcp.set_nonblocking(false).ok()?;
                return Some((tcp, done));
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                if done || expired {
                    return None;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
}

/// `spawn_stalled_tls_peer` accepts one socket, checks for ClientHello and holds the socket.
pub fn spawn_stalled_tls_peer() -> (SocketAddr, mpsc::Sender<()>, JoinHandle<StalledPeerOutcome>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let handle = thread::spawn(move || {
        let _ = ready_tx.send(());
        let Some((mut tcp, already_done)) = accept_until_done(&listener, &done_rx) else {
            return StalledPeerOutcome::NoBytes;
        };
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
        let mut first = [0u8; 1];
        let outcome = match tcp.read_exact(&mut first) {
            Ok(()) if first[0] == 0x16 => StalledPeerOutcome::ClientHello,
            Ok(()) => StalledPeerOutcome::UnexpectedByte(first[0]),
            Err(_) => StalledPeerOutcome::NoBytes,
        };
        if !already_done {
            let _ = done_rx.recv_timeout(Duration::from_secs(15));
        }
        outcome
    });
    let _ = ready_rx.recv();
    (addr, done_tx, handle)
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
