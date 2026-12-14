//! Tests for fail-closed `SSLWrite` errors, `shutdown` read semantics and handshake deadlines.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::cert_gen::{make_ca_and_localhost_server, now_unix};
use common::server::{spawn_raw_handshake_peer, spawn_server, ServerOpts};
use ofw_tls::{connect, connect_tcp, ServerName, Timeouts, TlsConfig, TlsError, TrustPolicy};

/// Wraps `TcpStream` to inject deterministic write errors on byte zero or mid-record.
struct FaultyWriteStream {
    inner: TcpStream,
    fail_kind: Option<io::ErrorKind>,
    allow_write_bytes: Option<usize>,
    write_calls_after_fault: usize,
    read_timeout_once: bool,
}

impl FaultyWriteStream {
    fn new(inner: TcpStream) -> Self {
        Self {
            inner,
            fail_kind: None,
            allow_write_bytes: None,
            write_calls_after_fault: 0,
            read_timeout_once: false,
        }
    }
}

impl Read for FaultyWriteStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.read_timeout_once {
            self.read_timeout_once = false;
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        self.inner.read(buf)
    }
}

impl Write for FaultyWriteStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(kind) = self.fail_kind {
            self.write_calls_after_fault += 1;
            if let Some(left) = &mut self.allow_write_bytes {
                if *left > 0 {
                    let take = buf.len().min(*left);
                    *left -= take;
                    return self.inner.write(&buf[..take]);
                }
            }
            return Err(io::Error::new(kind, "secret-write-fault-text"));
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn ca_localhost() -> (Vec<u8>, common::cert_gen::ServerIdentity) {
    let now = now_unix();
    make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400)
}

fn localhost_cfg(roots: &[Vec<u8>]) -> TlsConfig<'_> {
    TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(roots),
    )
}

fn connect_faulty_write(
    addr: std::net::SocketAddr,
    ca: &[u8],
) -> ofw_tls::TlsStream<FaultyWriteStream> {
    let roots = [ca.to_vec()];
    let tcp = TcpStream::connect(addr).unwrap();
    connect(FaultyWriteStream::new(tcp), localhost_cfg(&roots)).unwrap()
}

fn assert_write_fault_fails_closed(kind: io::ErrorKind, allow_bytes: Option<usize>) {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    });
    let mut client = connect_faulty_write(addr, &ca);
    client.get_mut().fail_kind = Some(kind);
    client.get_mut().allow_write_bytes = allow_bytes;
    assert_eq!(client.write(b"important-frame-payload").unwrap(), 23);
    let calls_before = client.get_ref().write_calls_after_fault;
    let err = client.flush().unwrap_err();
    assert_eq!(err.kind(), kind);
    assert!(!format!("{err} | {err:?}").contains("secret-write-fault-text"));
    assert_eq!(
        client.write(b"retry").unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    assert_eq!(client.get_ref().write_calls_after_fault, calls_before);
    assert_eq!(
        client.flush().unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    let _ = tx.send(());
    srv.join().unwrap();
}

#[test]
fn write_errors_and_timeouts_fail_closed_without_swallowing_or_duplicating() {
    assert_write_fault_fails_closed(io::ErrorKind::BrokenPipe, None);
    assert_write_fault_fails_closed(io::ErrorKind::WouldBlock, None);
    assert_write_fault_fails_closed(io::ErrorKind::TimedOut, Some(8));
}

#[test]
fn shutdown_before_eof_never_forges_peer_close_notify() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), |tls| {
        let _ = tls.write_all(b"truncated-payload");
        tls.drop_without_close_notify();
    });
    let roots = [ca];
    let mut client = connect_tcp(addr, Timeouts::default(), localhost_cfg(&roots)).unwrap();
    client.shutdown().unwrap();
    let err = client.read(&mut [0u8; 32]).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::NotConnected);
    srv.join().unwrap();
}

#[test]
fn shutdown_with_buffered_plaintext_fails_read_instead_of_returning_eof() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), |tls| {
        let _ = tls.write_all(b"hello world");
        tls.close_notify();
    });
    let roots = [ca];
    let mut client = connect_tcp(addr, Timeouts::default(), localhost_cfg(&roots)).unwrap();
    let mut first = [0u8; 5];
    client.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"hello");
    client.shutdown().unwrap();
    let err = client.read(&mut [0u8; 16]).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::NotConnected);
    srv.join().unwrap();
}

#[test]
fn shutdown_after_peer_close_notify_keeps_clean_eof() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), |tls| {
        let _ = tls.write_all(b"done");
        tls.close_notify();
    });
    let roots = [ca];
    let mut client = connect_tcp(addr, Timeouts::default(), localhost_cfg(&roots)).unwrap();
    let mut got = Vec::new();
    client.read_to_end(&mut got).unwrap();
    assert_eq!(got, b"done");
    client.shutdown().unwrap();
    assert_eq!(client.read(&mut [0u8; 8]).unwrap(), 0);
    srv.join().unwrap();
}

#[test]
fn failed_shutdown_still_blocks_reads_from_forging_eof() {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    });
    let mut client = connect_faulty_write(addr, &ca);
    client.get_mut().fail_kind = Some(io::ErrorKind::BrokenPipe);
    assert_eq!(
        client.shutdown().unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    assert_eq!(
        client.read(&mut [0u8; 8]).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    let _ = tx.send(());
    srv.join().unwrap();
}

const MAX_PRECONDITION_ATTEMPTS: usize = 5;

fn dribble_slow_loris(mut tcp: TcpStream) -> Option<Instant> {
    let mut first_sent = None;
    for _ in 0..100 {
        if tcp.write_all(&[0x02]).is_err() {
            break;
        }
        first_sent.get_or_insert_with(Instant::now);
        thread::sleep(Duration::from_millis(50));
    }
    first_sent
}

fn run_slow_loris_dribble_trial() -> bool {
    let (addr, cancel, srv) = spawn_raw_handshake_peer(dribble_slow_loris);
    let timeouts = Timeouts {
        connect: Duration::from_millis(2_050),
        read: Some(Duration::from_secs(6)),
        write: Some(Duration::from_secs(6)),
    };
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::SystemRoots,
    );
    let started = Instant::now();
    let res = connect_tcp(addr, timeouts, cfg);
    let finished = Instant::now();
    let elapsed = finished.duration_since(started);
    let err = res.err();
    cancel.store(true, Ordering::Release);
    if srv.join().unwrap().is_none_or(|at| at >= finished) {
        return false;
    }
    let err = err.expect("slow-loris handshake must fail");
    assert!(elapsed >= timeouts.connect, "early {elapsed:?}");
    assert!(elapsed < Duration::from_millis(2_950), "took {elapsed:?}");
    assert!(
        matches!(&err, TlsError::Io(e) if e.kind() == io::ErrorKind::TimedOut),
        "expected TimedOut, got {err:?}"
    );
    true
}

#[test]
fn slow_loris_handshake_dribble_hits_aggregate_connect_deadline() {
    for _ in 0..MAX_PRECONDITION_ATTEMPTS {
        if run_slow_loris_dribble_trial() {
            return;
        }
    }
    panic!(
        "precondition failed: no dribble byte sent before connect returned in {MAX_PRECONDITION_ATTEMPTS} attempts"
    );
}

#[test]
fn connect_tcp_restores_configured_io_timeouts_after_handshake() {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    });
    let roots = [ca];
    let timeouts = Timeouts {
        connect: Duration::from_secs(10),
        read: None,
        write: Some(Duration::from_millis(750)),
    };
    let client = connect_tcp(addr, timeouts, localhost_cfg(&roots)).unwrap();
    assert_eq!(client.get_ref().read_timeout().unwrap(), None);
    assert_eq!(
        client.get_ref().write_timeout().unwrap(),
        Some(Duration::from_millis(750))
    );
    let _ = tx.send(());
    srv.join().unwrap();
}

#[test]
fn idle_timed_out_read_preserves_live_tls_session() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), |tls| {
        let mut buf = [0u8; 16];
        if let Ok(n) = tls.read_some(&mut buf) {
            let _ = tls.write_all(&buf[..n]);
        }
        tls.close_notify();
    });
    let mut client = connect_faulty_write(addr, &ca);
    client.get_mut().read_timeout_once = true;
    assert_eq!(
        client.read(&mut [0u8; 8]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    client.write_all(b"ping").unwrap();
    let mut reply = Vec::new();
    client.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, b"ping");
    srv.join().unwrap();
}
