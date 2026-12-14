//! These tests check aggregate connect deadlines across handshake stalls, rounding and pin lookups.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ofw_tls::{connect_tcp, ServerName, Timeouts, TlsConfig, TlsError, TrustPolicy};

fn dribble_window(tcp: &mut TcpStream, dribble_for: Duration) -> usize {
    let stop_at = Instant::now() + dribble_for;
    let mut sent = 0usize;
    while Instant::now() < stop_at {
        if tcp.write_all(&[0x02]).is_err() {
            break;
        }
        sent += 1;
        thread::sleep(Duration::from_millis(50));
    }
    sent
}

fn spawn_dribble_then_stall_server(dribble_for: Duration) -> (SocketAddr, JoinHandle<usize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (ready_tx, ready_rx) = mpsc::channel();
    let srv = thread::spawn(move || {
        let _ = ready_tx.send(());
        let Ok((mut tcp, _)) = listener.accept() else {
            return 0;
        };
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
        let mut req = [0u8; 512];
        if tcp.read(&mut req).unwrap_or(0) == 0
            || tcp.write_all(&[0x16, 0x03, 0x03, 0x04, 0x00]).is_err()
        {
            return 0;
        }
        let sent = dribble_window(&mut tcp, dribble_for);
        let _ = tcp.read(&mut req);
        sent
    });
    let _ = ready_rx.recv();
    (addr, srv)
}

#[test]
fn dribble_then_stall_handshake_hits_aggregate_connect_deadline() {
    let (addr, srv) = spawn_dribble_then_stall_server(Duration::from_millis(1_250));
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
    let err = connect_tcp(addr, timeouts, cfg).unwrap_err();
    let elapsed = started.elapsed();
    assert!(elapsed >= timeouts.connect, "early {elapsed:?}");
    assert!(elapsed < Duration::from_millis(2_950), "took {elapsed:?}");
    let is_timeout = matches!(
        &err,
        TlsError::Io(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
    );
    assert!(is_timeout, "expected timeout error, got {err:?}");
    assert!(srv.join().unwrap() > 0, "no dribble sent");
}
