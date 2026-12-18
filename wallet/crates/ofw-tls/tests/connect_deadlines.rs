//! These tests check aggregate connect deadlines across handshake stalls, rounding and pin lookups.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

use std::cell::Cell;
use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::cert_gen::{make_electrum_self_signed, now_unix};
use common::keys::SERVER_KEY_A;
use common::server::{
    dribble_qualified, spawn_delayed_server, spawn_raw_handshake_peer, ServerOpts,
};
use ofw_tls::{
    connect_tcp, CertPin, MemoryPinStore, PinKind, PinStore, PinTarget, ServerName, Timeouts,
    TlsConfig, TlsError, TrustPolicy,
};

struct SlowLookupStore {
    inner: MemoryPinStore,
    get_delay: Duration,
    gets: Cell<usize>,
}

impl SlowLookupStore {
    fn new(get_delay: Duration) -> Self {
        Self {
            inner: MemoryPinStore::new(),
            get_delay,
            gets: Cell::new(0),
        }
    }
}

impl PinStore for SlowLookupStore {
    fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String> {
        self.gets.set(self.gets.get() + 1);
        thread::sleep(self.get_delay);
        self.inner.get_pin(target)
    }

    fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String> {
        self.inner.record_first_use(target, pin)
    }
}

fn dribble_window(tcp: &mut TcpStream, dribble_for: Duration) -> Option<Instant> {
    let stop_at = Instant::now() + dribble_for;
    let mut last_sent = None;
    while Instant::now() < stop_at {
        if tcp.write_all(&[0x02]).is_err() {
            return last_sent;
        }
        last_sent = Some(Instant::now());
        thread::sleep(Duration::from_millis(50));
    }
    if tcp.write_all(&[0x02]).is_ok() {
        last_sent = Some(Instant::now());
    }
    last_sent
}

fn run_dribble_then_stall_trial() -> bool {
    let (done_tx, done_rx) = mpsc::channel();
    let (addr, cancel, srv) = spawn_raw_handshake_peer(move |mut tcp| {
        let last_sent = dribble_window(&mut tcp, Duration::from_millis(1_250));
        let _ = done_rx.recv_timeout(Duration::from_secs(10));
        last_sent
    });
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
    cancel.store(true, Ordering::Release);
    let _ = done_tx.send(());
    let last_sent = srv.join().unwrap();
    assert!(elapsed >= timeouts.connect, "early {elapsed:?}");
    assert!(elapsed < Duration::from_millis(2_950), "took {elapsed:?}");
    assert!(matches!(&err, TlsError::Io(e) if e.kind() == io::ErrorKind::TimedOut));
    last_sent
        .is_some_and(|at| at.saturating_duration_since(started) >= Duration::from_millis(1_100))
}

#[test]
fn dribble_then_stall_handshake_hits_aggregate_connect_deadline() {
    for _ in 0..3 {
        if run_dribble_then_stall_trial() {
            return;
        }
    }
    panic!("no trial recorded a late enough dribble byte");
}

#[test]
fn two_stage_slow_handshake_and_pin_lookup_exceeds_aggregate_deadline() {
    let id = make_electrum_self_signed(&SERVER_KEY_A, 1, now_unix());
    let delay = Duration::from_millis(2_100);
    let (addr, cancel, srv) =
        spawn_delayed_server(id, ServerOpts::default(), delay, |tls| tls.close_notify());
    let server = ServerName::parse("electrum.local").unwrap();
    let target = PinTarget::new(server.clone(), 50002);
    let mut store = SlowLookupStore::new(delay);
    let budget = Duration::from_millis(4_050);
    let trust = TrustPolicy::Tofu {
        target: target.clone(),
        kind: PinKind::LeafSha256,
        store: &mut store,
    };
    let timeouts = Timeouts {
        connect: budget,
        ..Timeouts::default()
    };
    let started = Instant::now();
    let res = connect_tcp(addr, timeouts, TlsConfig::new(server, trust));
    let elapsed = started.elapsed();
    cancel.store(true, Ordering::Release);
    srv.join().unwrap();
    assert_eq!(store.gets.get(), 1, "slow get_pin must run");
    assert!(elapsed >= budget, "early {elapsed:?}");
    assert!(elapsed < Duration::from_secs(9), "slow {elapsed:?}");
    assert!(matches!(&res.unwrap_err(), TlsError::Io(e) if e.kind() == io::ErrorKind::TimedOut));
    assert_eq!(store.inner.get_pin(&target).unwrap(), None);
}

#[test]
fn dribble_precondition_rejects_single_byte_and_post_deadline_writes() {
    let started = Instant::now();
    let budget = Duration::from_millis(2_050);
    let t1 = started + Duration::from_millis(50);
    let t2 = started + Duration::from_millis(1_200);
    let late = started + Duration::from_millis(2_060);
    assert!(!dribble_qualified(&[], started, budget));
    assert!(!dribble_qualified(&[(t1, t1)], started, budget));
    assert!(!dribble_qualified(&[(t2, t2)], started, budget));
    assert!(!dribble_qualified(&[(t1, t2)], started, budget));
    assert!(!dribble_qualified(&[(t1, t1), (t2, late)], started, budget));
    assert!(!dribble_qualified(
        &[(late, late), (late, late)],
        started,
        budget
    ));
    assert!(dribble_qualified(&[(t1, t1), (t2, t2)], started, budget));
}
