//! Regression tests for Electrum framing, subscriptions, protocol version, deadlines and cleanup.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ofw_electrum::{
    ElectrumClient, ElectrumError, ElectrumLimits, Notification, ScriptHash, StatusHash,
    StreamTimeout,
};

const VER_14: &str = r#"{"jsonrpc":"2.0","id":1,"result":["Mock","1.4"]}"#;
const VER_142: &str = r#"{"jsonrpc":"2.0","id":1,"result":["Mock","1.4.2"]}"#;

#[derive(Default)]
struct SpyState {
    read_delay: Duration,
    current_write_timeout: Option<Duration>,
    write_timeout_seen_on_read: Vec<Option<Duration>>,
    extra_ready: VecDeque<u8>,
}

struct SpyStream {
    ready: VecDeque<u8>,
    turns: VecDeque<Vec<u8>>,
    spy: Arc<Mutex<SpyState>>,
    dropped: Arc<AtomicBool>,
}

impl SpyStream {
    fn new(
        ready_lines: &[&str],
        turns: &[&[&str]],
    ) -> (Self, Arc<Mutex<SpyState>>, Arc<AtomicBool>) {
        let mut ready = VecDeque::new();
        for line in ready_lines {
            ready.extend(line.as_bytes());
            ready.push_back(b'\n');
        }
        let mut turn_q = VecDeque::new();
        for group in turns {
            let mut bytes = Vec::new();
            for line in *group {
                bytes.extend_from_slice(line.as_bytes());
                bytes.push(b'\n');
            }
            turn_q.push_back(bytes);
        }
        let spy = Arc::new(Mutex::new(SpyState::default()));
        let dropped = Arc::new(AtomicBool::new(false));
        let stream = Self {
            ready,
            turns: turn_q,
            spy: Arc::clone(&spy),
            dropped: Arc::clone(&dropped),
        };
        (stream, spy, dropped)
    }
}

impl Drop for SpyStream {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

impl Read for SpyStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let delay = {
            let mut st = self.spy.lock().unwrap();
            let wt = st.current_write_timeout;
            st.write_timeout_seen_on_read.push(wt);
            self.ready.extend(st.extra_ready.drain(..));
            st.read_delay
        };
        if !delay.is_zero() {
            thread::sleep(delay);
        }
        let mut n = 0;
        while n < buf.len() {
            let Some(b) = self.ready.pop_front() else {
                break;
            };
            buf[n] = b;
            n += 1;
        }
        Ok(n)
    }
}

impl Write for SpyStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &b in buf {
            if b == b'\n' {
                if let Some(next) = self.turns.pop_front() {
                    self.ready.extend(next);
                }
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl StreamTimeout for SpyStream {
    fn set_read_timeout(&mut self, _timeout: Option<Duration>) -> io::Result<()> {
        Ok(())
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.spy.lock().unwrap().current_write_timeout = timeout;
        Ok(())
    }
}

fn hdr_push(height: u64, fill: u8) -> String {
    let hex = format!("{fill:02x}").repeat(80);
    format!(
        r#"{{"jsonrpc":"2.0","method":"blockchain.headers.subscribe","params":[{{"height":{height},"hex":"{hex}"}}]}}"#
    )
}

#[test]
fn buffered_unsolicited_response_before_request_is_rejected_and_poisons() {
    let pre_sent = r#"{"jsonrpc":"2.0","id":2,"result":null}"#;
    let (stream, _, dropped) = SpyStream::new(&[VER_14, pre_sent], &[]);
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert!(matches!(client.ping(), Err(ElectrumError::IdMismatch)));
    assert!(client.is_closed());
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn premature_first_time_header_notification_before_ack_is_not_queued() {
    let stale_push = hdr_push(100, 0xaa);
    let ack = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":{{"height":101,"hex":"{}"}}}}"#,
        "bb".repeat(80)
    );
    let (stream, _, _) = SpyStream::new(&[], &[&[VER_14], &[&stale_push, &ack]]);
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    let tip = client.subscribe_headers().unwrap();
    assert_eq!(tip.height, 101);
    assert!(
        client.drain_notifications().is_empty(),
        "premature height-100 notification must not survive initial height-101 ACK"
    );
}

#[test]
fn negotiates_version_142_for_unsubscribe() {
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0x05]);
    let (s142, _, _) = SpyStream::new(
        &[],
        &[
            &[VER_142],
            &[r#"{"jsonrpc":"2.0","id":2,"result":null}"#],
            &[r#"{"jsonrpc":"2.0","id":3,"result":true}"#],
        ],
    );
    let mut c142 =
        ElectrumClient::from_stream(s142, Duration::from_secs(2), ElectrumLimits::default())
            .expect("1.4.2 server accepted");
    assert_eq!(c142.server_version().1, "1.4.2");
    assert_eq!(c142.subscribe_scripthash(sh).unwrap(), None);
    assert!(c142.unsubscribe_scripthash(sh).unwrap());
}

#[test]
fn version_14_gates_unsubscribe_without_closing() {
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0x05]);
    let (s14, _, _) = SpyStream::new(
        &[],
        &[
            &[VER_14],
            &[r#"{"jsonrpc":"2.0","id":2,"result":null}"#],
            &[r#"{"jsonrpc":"2.0","id":3,"result":null}"#],
        ],
    );
    let mut c14 =
        ElectrumClient::from_stream(s14, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert_eq!(c14.subscribe_scripthash(sh).unwrap(), None);
    assert!(matches!(
        c14.unsubscribe_scripthash(sh),
        Err(ElectrumError::Protocol)
    ));
    assert!(!c14.is_closed());
    c14.ping().unwrap();
}

#[test]
fn malformed_subscription_payload_poisons_and_drops_stream_and_subs() {
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0x06]);
    let (stream, _, dropped) = SpyStream::new(
        &[],
        &[&[VER_14], &[r#"{"jsonrpc":"2.0","id":2,"result":123}"#]],
    );
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert!(matches!(
        client.subscribe_scripthash(sh),
        Err(ElectrumError::Protocol)
    ));
    assert!(client.is_closed());
    assert!(dropped.load(Ordering::SeqCst));
    assert!(!format!("{client:?}").contains("subscribed_count: 1"));
}

#[test]
fn read_line_arms_write_timeout_and_rechecks_deadline_after_read() {
    let (stream, spy, _) = SpyStream::new(
        &[],
        &[&[VER_14], &[r#"{"jsonrpc":"2.0","id":2,"result":null}"#]],
    );
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_millis(80), ElectrumLimits::default())
            .unwrap();
    {
        let mut st = spy.lock().unwrap();
        assert!(
            st.write_timeout_seen_on_read.iter().all(|t| t.is_some()),
            "write timeout must be armed during reads: {:?}",
            st.write_timeout_seen_on_read
        );
        st.read_delay = Duration::from_millis(120);
    }
    let started = Instant::now();
    assert!(matches!(client.ping(), Err(ElectrumError::TimedOut)));
    assert!(started.elapsed() >= Duration::from_millis(80));
    assert!(client.is_closed());
}

#[test]
fn resubscribe_keeps_existing_subscription_active_for_interleaved_pushes() {
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0x09]);
    let st = StatusHash::from_bytes([0x44; 32]);
    let push = format!(
        r#"{{"jsonrpc":"2.0","method":"blockchain.scripthash.subscribe","params":["{}","{}"]}}"#,
        sh.to_hex(),
        st.to_hex()
    );
    let (stream, _, _) = SpyStream::new(
        &[],
        &[
            &[VER_14],
            &[r#"{"jsonrpc":"2.0","id":2,"result":null}"#],
            &[&push, r#"{"jsonrpc":"2.0","id":3,"result":null}"#],
        ],
    );
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert_eq!(client.subscribe_scripthash(sh).unwrap(), None);
    assert_eq!(client.subscribe_scripthash(sh).unwrap(), None);
    assert_eq!(
        client.drain_notifications(),
        vec![Notification::ScriptHash {
            scripthash: sh,
            status: Some(st),
        }]
    );
}

#[test]
fn poll_notification_rejects_late_line_after_wait_expires() {
    let ack = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":{{"height":11,"hex":"{}"}}}}"#,
        "11".repeat(80)
    );
    let (stream, spy, _) = SpyStream::new(&[], &[&[VER_14], &[&ack]]);
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert_eq!(client.subscribe_headers().unwrap().height, 11);
    {
        let mut st = spy.lock().unwrap();
        st.read_delay = Duration::from_millis(80);
        st.extra_ready.extend(hdr_push(12, 0xaa).as_bytes());
        st.extra_ready.push_back(b'\n');
    }
    let err = client
        .poll_notification(Duration::from_millis(30))
        .unwrap_err();
    assert!(matches!(err, ElectrumError::TimedOut), "got {err:?}");
    assert!(client.is_closed());
}
