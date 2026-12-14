//! Regression tests for macOS TLS write/read failure states, deadlines and buffered streams.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

use std::cell::Cell;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::cert_gen::{make_ca_and_localhost_server, make_electrum_self_signed, now_unix};
use common::keys::SERVER_KEY_A;
use common::server::{spawn_cancellable_server, spawn_server, ServerOpts, ServerTls};
use ofw_tls::{
    connect, connect_tcp, CertPin, MemoryPinStore, PinKind, PinStore, PinTarget, ServerName,
    Timeouts, TlsConfig, TlsError, TlsStream, TofuOutcome, TrustPolicy,
};

struct BufferedDuplexStream {
    inner: TcpStream,
    buf: Vec<u8>,
}

impl Read for BufferedDuplexStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for BufferedDuplexStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.buf.is_empty() {
            self.inner.write_all(&self.buf)?;
            self.buf.clear();
        }
        self.inner.flush()
    }
}

struct CountingFaultStream {
    inner: TcpStream,
    fail_write: Option<io::ErrorKind>,
    allow_write_bytes: Option<usize>,
    reads_after_fault: usize,
    writes_after_fault: usize,
}

impl Read for CountingFaultStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.fail_write.is_some() {
            self.reads_after_fault += 1;
        }
        self.inner.read(buf)
    }
}

impl Write for CountingFaultStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Some(kind) = self.fail_write else {
            return self.inner.write(buf);
        };
        self.writes_after_fault += 1;
        if let Some(left) = &mut self.allow_write_bytes {
            if *left > 0 {
                let take = buf.len().min(*left);
                *left -= take;
                return self.inner.write(&buf[..take]);
            }
        }
        Err(io::Error::new(kind, "secret-counting-fault"))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct SlowPinStore {
    inner: MemoryPinStore,
    get_delay: Duration,
    record_delay: Duration,
    gets: Cell<usize>,
}

impl PinStore for SlowPinStore {
    fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String> {
        self.gets.set(self.gets.get() + 1);
        thread::sleep(self.get_delay);
        self.inner.get_pin(target)
    }

    fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String> {
        thread::sleep(self.record_delay);
        self.inner.record_first_use(target, pin)
    }
}

fn ca_localhost() -> (Vec<u8>, common::cert_gen::ServerIdentity) {
    let now = now_unix();
    make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400)
}

fn connect_counting(addr: SocketAddr, ca: &[u8]) -> TlsStream<CountingFaultStream> {
    let roots = [ca.to_vec()];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let stream = CountingFaultStream {
        inner: TcpStream::connect(addr).unwrap(),
        fail_write: None,
        allow_write_bytes: None,
        reads_after_fault: 0,
        writes_after_fault: 0,
    };
    connect(stream, cfg).unwrap()
}

fn echo_once(tls: &mut ServerTls) {
    let mut buf = [0u8; 64];
    if let Ok(n) = tls.read_some(&mut buf) {
        let _ = tls.write_all(&buf[..n]);
    }
    tls.close_notify();
}

#[test]
fn buffered_transport_completes_handshake_without_stalling() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), echo_once);
    let tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    tcp.set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let mut client = connect(
        BufferedDuplexStream {
            inner: tcp,
            buf: Vec::new(),
        },
        cfg,
    )
    .expect("handshake flushes");
    client.write_all(b"buffered-ping").unwrap();
    client.flush().unwrap();
    let mut reply = Vec::new();
    client.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, b"buffered-ping");
    srv.join().unwrap();
}

#[test]
fn failed_write_blocks_subsequent_read_without_touching_transport() {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    });
    let mut client = connect_counting(addr, &ca);
    client.get_mut().fail_write = Some(io::ErrorKind::WouldBlock);
    assert_eq!(client.write(b"queued-payload").unwrap(), 14);
    let (w0, r0) = (
        client.get_ref().writes_after_fault,
        client.get_ref().reads_after_fault,
    );
    assert_eq!(
        client.read(&mut [0u8; 16]).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    assert_eq!(client.get_ref().writes_after_fault, w0);
    assert_eq!(client.get_ref().reads_after_fault, r0);
    assert_eq!(
        client.flush().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert_eq!(client.get_ref().writes_after_fault, w0);
    let _ = tx.send(());
    srv.join().unwrap();
}

#[test]
fn multi_record_partial_write_reports_accepted_count_then_deferred_error() {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |tls| {
        let mut sink = [0u8; 4096];
        while rx.try_recv().is_err() && tls.read_some(&mut sink).is_ok() {}
    });
    let mut client = connect_counting(addr, &ca);
    client.get_mut().fail_write = Some(io::ErrorKind::WouldBlock);
    client.get_mut().allow_write_bytes = Some(17_000);
    let n = client.write(&vec![0x42u8; 24_000]).unwrap();
    assert!(n > 0 && n <= 24_000);
    let calls_before = client.get_ref().writes_after_fault;
    let e1 = client.write(b"tail").unwrap_err().kind();
    assert_eq!(
        (e1, client.get_ref().writes_after_fault),
        (io::ErrorKind::WouldBlock, calls_before)
    );
    assert_eq!(
        client.write(b"again").unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    let _ = tx.send(());
    drop(client);
    srv.join().unwrap();
}

#[test]
fn failed_shutdown_stays_failed_on_second_call() {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    });
    let mut client = connect_counting(addr, &ca);
    client.get_mut().fail_write = Some(io::ErrorKind::BrokenPipe);
    assert_eq!(
        client.shutdown().unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    assert_eq!(
        client.shutdown().unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    let _ = tx.send(());
    srv.join().unwrap();
}

type SlowPinRun = (
    Result<TlsStream<TcpStream>, TlsError>,
    Duration,
    SlowPinStore,
    PinTarget,
);

fn connect_slow_pin(connect: Duration, get_delay: Duration, record_delay: Duration) -> SlowPinRun {
    let id = make_electrum_self_signed(&SERVER_KEY_A, 1, now_unix());
    let (addr, cancel, srv) =
        spawn_cancellable_server(id, ServerOpts::default(), ServerTls::close_notify);
    let server = ServerName::parse("electrum.local").unwrap();
    let target = PinTarget::new(server.clone(), 50002);
    let mut store = SlowPinStore {
        inner: MemoryPinStore::new(),
        get_delay,
        record_delay,
        gets: Cell::new(0),
    };
    let trust = TrustPolicy::Tofu {
        target: target.clone(),
        kind: PinKind::LeafSha256,
        store: &mut store,
    };
    let timeouts = Timeouts {
        connect,
        ..Default::default()
    };
    let started = Instant::now();
    let res = connect_tcp(addr, timeouts, TlsConfig::new(server, trust));
    let elapsed = started.elapsed();
    cancel.store(true, Ordering::Release);
    srv.join().unwrap();
    (res, elapsed, store, target)
}

#[test]
fn slow_pin_lookup_times_out_while_committed_first_use_succeeds() {
    let budget = Duration::from_millis(2_050);
    let delay = Duration::from_millis(2_100);
    let (res, elapsed, store, target) = connect_slow_pin(budget, delay, Duration::ZERO);
    assert_eq!(store.gets.get(), 1, "slow get_pin must run");
    assert!(elapsed >= budget, "early {elapsed:?}");
    assert!(elapsed < Duration::from_secs(6), "slow {elapsed:?}");
    assert!(matches!(&res.unwrap_err(), TlsError::Io(e) if e.kind() == io::ErrorKind::TimedOut));
    assert_eq!(store.inner.get_pin(&target).unwrap(), None);

    let (ok_res, ok_elapsed, ok_store, ok_target) = connect_slow_pin(budget, Duration::ZERO, delay);
    assert!(ok_elapsed >= budget, "commit delay {ok_elapsed:?}");
    let stream = ok_res.expect("committed TOFU pin must not fail with TimedOut");
    assert!(matches!(
        stream.tofu_outcome(),
        TofuOutcome::PinnedFirstUse(_)
    ));
    assert!(ok_store.inner.get_pin(&ok_target).unwrap().is_some());
}
