//! Tests for TLS close_notify truncation, chunking, retries, bit-flips, panics and timeouts.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::cert_gen::{make_ca_and_localhost_server, now_unix};
use common::server::{spawn_server, ServerOpts, ServerTls, WireFault};
use ofw_http::{exchange, HttpError, Limits, Request};
use ofw_tls::{connect, connect_tcp, ServerName, Timeouts, TlsConfig, TrustPolicy};

/// Wraps a stream with small chunk limits, `Interrupted` errors, or post-handshake faults.
struct FaultyStream {
    inner: TcpStream,
    max_chunk: usize,
    interrupt_every: usize,
    ops: usize,
    panic_on_read: bool,
    panic_on_write: bool,
    timeout_on_read: bool,
}

impl FaultyStream {
    fn new(inner: TcpStream, max_chunk: usize, interrupt_every: usize) -> Self {
        Self {
            inner,
            max_chunk,
            interrupt_every,
            ops: 0,
            panic_on_read: false,
            panic_on_write: false,
            timeout_on_read: false,
        }
    }
}

impl Read for FaultyStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.panic_on_read {
            panic!("inner read panicked");
        }
        if self.timeout_on_read {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "secret-timeout-text",
            ));
        }
        self.ops += 1;
        if self.interrupt_every > 0 && self.ops.is_multiple_of(self.interrupt_every) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let cap = buf.len().min(self.max_chunk);
        self.inner.read(&mut buf[..cap])
    }
}

impl Write for FaultyStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.panic_on_write {
            panic!("inner write panicked");
        }
        self.ops += 1;
        if self.interrupt_every > 0 && self.ops.is_multiple_of(self.interrupt_every) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let cap = buf.len().min(self.max_chunk);
        self.inner.write(&buf[..cap])
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn ca_localhost() -> (Vec<u8>, common::cert_gen::ServerIdentity) {
    let now = now_unix();
    make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400)
}

fn read_http_head(tls: &mut ServerTls) {
    let mut got = Vec::new();
    let mut chunk = [0u8; 256];
    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
        let Ok(n) = tls.read_some(&mut chunk) else {
            break;
        };
        if n == 0 {
            break;
        }
        got.extend_from_slice(&chunk[..n]);
    }
}

#[test]
fn http_body_without_close_notify_fails_with_unexpected_eof() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), |tls| {
        read_http_head(tls);
        let _ = tls.write_all(b"HTTP/1.1 200 OK\r\n\r\npartial");
        tls.drop_without_close_notify();
    });
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let mut client = connect_tcp(addr, Timeouts::default(), cfg).unwrap();
    let req = Request::new("GET", "localhost", "/");
    let err = exchange(&mut client, &req, Limits::default()).unwrap_err();
    assert!(matches!(err, HttpError::UnexpectedEof), "got {err:?}");
    srv.join().unwrap();
}

#[test]
fn http_body_with_coalesced_close_notify_returns_complete_body() {
    let (ca, id) = ca_localhost();
    let opts = ServerOpts {
        fault: WireFault::CoalescePostHandshake,
        ..Default::default()
    };
    let (addr, srv) = spawn_server(id, opts, |tls| {
        read_http_head(tls);
        let _ = tls.write_all(b"HTTP/1.1 200 OK\r\n\r\npartial");
        tls.close_notify();
    });
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let mut client = connect_tcp(addr, Timeouts::default(), cfg).unwrap();
    let req = Request::new("GET", "localhost", "/");
    let resp = exchange(&mut client, &req, Limits::default()).unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"partial");
    srv.join().unwrap();
}

fn run_chunked_round_trip(chunk: usize) {
    let (ca, id) = ca_localhost();
    let expected: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
    let payload_len = expected.len();
    let opts = ServerOpts {
        fault: WireFault::ChunkWrites(chunk),
        ..Default::default()
    };
    let (addr, srv) = spawn_server(id, opts, move |tls| echo_exact_bytes(tls, payload_len));
    let faulty = FaultyStream::new(TcpStream::connect(addr).unwrap(), chunk, 5);
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let mut client = connect(faulty, cfg).unwrap();
    assert_eq!(client.write(&[]).unwrap(), 0);
    assert_eq!(client.read(&mut []).unwrap(), 0);
    client.write_all(&expected).unwrap();
    client.flush().unwrap();
    let mut reply = Vec::new();
    client.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, expected);
    srv.join().unwrap();
}

fn echo_exact_bytes(tls: &mut ServerTls, len: usize) {
    let mut got = Vec::with_capacity(len);
    let mut buf = [0u8; 512];
    while got.len() < len {
        let n = tls.read_some(&mut buf).unwrap();
        got.extend_from_slice(&buf[..n]);
    }
    tls.write_all(&got).unwrap();
    tls.close_notify();
}

#[test]
fn handles_1byte_7byte_chunking_interrupted_and_zero_len_buffers() {
    run_chunked_round_trip(1);
    run_chunked_round_trip(7);
}

#[test]
fn ciphertext_bit_flip_fails_read_with_invalid_data() {
    let (ca, id) = ca_localhost();
    let opts = ServerOpts {
        fault: WireFault::FlipFirstAppData,
        ..Default::default()
    };
    let (addr, srv) = spawn_server(id, opts, |tls| {
        let _ = tls.write_all(b"tampered application record");
        tls.close_notify();
    });
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let mut client = connect_tcp(addr, Timeouts::default(), cfg).unwrap();
    let mut buf = [0u8; 64];
    let err = client.read(&mut buf).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    srv.join().unwrap();
}

#[test]
fn catches_inner_stream_panics_across_ffi_boundary_without_ub() {
    for panic_read in [true, false] {
        let (ca, id) = ca_localhost();
        let (tx, rx) = mpsc::channel();
        let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
            let _ = rx.recv_timeout(Duration::from_secs(10));
        });
        let tcp = TcpStream::connect(addr).unwrap();
        let roots = [ca];
        let cfg = TlsConfig::new(
            ServerName::parse("localhost").unwrap(),
            TrustPolicy::CustomRoots(&roots),
        );
        let mut client = connect(FaultyStream::new(tcp, 4096, 0), cfg).unwrap();
        client.get_mut().panic_on_read = panic_read;
        client.get_mut().panic_on_write = !panic_read;
        let caught = catch_unwind(AssertUnwindSafe(move || {
            let mut buf = [0u8; 16];
            if panic_read {
                let _ = client.read(&mut buf);
            } else {
                let _ = client.write(b"trigger");
            }
        }));
        assert!(caught.is_err());
        let _ = tx.send(());
        srv.join().unwrap();
    }
}

#[test]
fn socket_read_timeout_fires_on_stalled_peer() {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    });
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let budget = Duration::from_millis(200);
    let timeouts = Timeouts {
        connect: Duration::from_secs(10),
        read: Some(budget),
        write: Some(Duration::from_secs(10)),
    };
    let mut client = connect_tcp(addr, timeouts, cfg).unwrap();
    let started = Instant::now();
    let err = client.read(&mut [0u8; 16]).unwrap_err();
    let elapsed = started.elapsed();
    assert!(elapsed >= budget, "early {elapsed:?}");
    assert!(elapsed < Duration::from_millis(950), "slow {elapsed:?}");
    assert!(matches!(
        err.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ));
    let _ = tx.send(());
    srv.join().unwrap();
}

#[test]
fn custom_timed_out_error_propagates_without_leaking_payload() {
    let (ca, id) = ca_localhost();
    let (tx, rx) = mpsc::channel();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), move |_tls| {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    });
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let tcp = TcpStream::connect(addr).unwrap();
    let mut client = connect(FaultyStream::new(tcp, 4096, 0), cfg).unwrap();
    client.get_mut().timeout_on_read = true;
    let err = client.read(&mut [0u8; 16]).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(!format!("{err} | {err:?}").contains("secret-timeout-text"));
    let _ = tx.send(());
    srv.join().unwrap();
}
