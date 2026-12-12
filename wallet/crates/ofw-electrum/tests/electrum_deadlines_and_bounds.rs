//! Additional regression tests for partial pre-request frames, write chunking, shutdown and bounds.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ofw_electrum::{
    DeadlineTcp, ElectrumClient, ElectrumError, ElectrumLimits, ElectrumTimeouts, LineStream,
    Notification, ScriptHash, StatusHash, StreamTimeout, Txid,
};

const VER_14: &str = "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":[\"Mock\",\"1.4\"]}\n";
const VER_142: &str = "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":[\"Mock\",\"1.4.2\"]}\n";

struct ChunkedStream {
    chunks: VecDeque<Vec<u8>>,
    turns: VecDeque<Vec<u8>>,
    writes: Arc<AtomicUsize>,
    dropped: Arc<AtomicBool>,
}

impl ChunkedStream {
    fn new(chunks: &[&[u8]], turns: &[&str]) -> (Self, Arc<AtomicUsize>, Arc<AtomicBool>) {
        let writes = Arc::new(AtomicUsize::new(0));
        let dropped = Arc::new(AtomicBool::new(false));
        let s = Self {
            chunks: chunks.iter().map(|c| c.to_vec()).collect(),
            turns: turns
                .iter()
                .map(|t| format!("{t}\n").into_bytes())
                .collect(),
            writes: Arc::clone(&writes),
            dropped: Arc::clone(&dropped),
        };
        (s, writes, dropped)
    }
}

impl Drop for ChunkedStream {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

impl Read for ChunkedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(mut front) = self.chunks.pop_front() else {
            return Ok(0);
        };
        let n = front.len().min(buf.len());
        buf[..n].copy_from_slice(&front[..n]);
        if n < front.len() {
            self.chunks.push_front(front.split_off(n));
        }
        Ok(n)
    }
}

impl Write for ChunkedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &b in buf {
            if b == b'\n' {
                self.writes.fetch_add(1, Ordering::SeqCst);
                if let Some(next) = self.turns.pop_front() {
                    self.chunks.push_back(next);
                }
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl StreamTimeout for ChunkedStream {
    fn set_read_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }

    fn set_write_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn partial_buffered_unsolicited_response_poisons_before_writing_request() {
    let first = format!("{VER_14}{{\"jsonrpc\":\"2.0\",\"id\":2,\"re");
    let second = b"sult\":null}\n";
    let (stream, writes, dropped) = ChunkedStream::new(&[first.as_bytes(), second], &[]);
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert!(matches!(client.ping(), Err(ElectrumError::IdMismatch)));
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert!(client.is_closed());
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn unsolicited_push_buffered_before_subscribe_headers_is_still_rejected() {
    let hex = "aa".repeat(80);
    let push = format!(
        "{VER_14}{{\"jsonrpc\":\"2.0\",\"method\":\"blockchain.headers.subscribe\",\"params\":[{{\"height\":9,\"hex\":\"{hex}\"}}]}}\n"
    );
    let (stream, writes, dropped) = ChunkedStream::new(&[push.as_bytes()], &[]);
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert!(matches!(
        client.subscribe_headers(),
        Err(ElectrumError::UnsolicitedSubscription)
    ));
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn coalesced_subscribed_notification_survives_before_next_request() {
    let hex = "cc".repeat(80);
    let ack_and_push = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"height\":50,\"hex\":\"{hex}\"}}}}\n{{\"jsonrpc\":\"2.0\",\"method\":\"blockchain.headers.subscribe\",\"params\":[{{\"height\":51,\"hex\":\"{hex}\"}}]}}"
    );
    let (stream, _, _) = ChunkedStream::new(
        &[VER_14.as_bytes()],
        &[&ack_and_push, r#"{"jsonrpc":"2.0","id":3,"result":null}"#],
    );
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert_eq!(client.subscribe_headers().unwrap().height, 50);
    client.ping().unwrap();
    let notes = client.drain_notifications();
    assert_eq!(notes.len(), 1);
    assert!(matches!(notes[0], Notification::Header(tip) if tip.height == 51));
}

#[test]
fn premature_first_time_scripthash_push_is_ignored_then_active_after_ack() {
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0x11]);
    let old_st = StatusHash::from_bytes([0x11; 32]);
    let new_st = StatusHash::from_bytes([0x22; 32]);
    let turn2 = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"blockchain.scripthash.subscribe\",\"params\":[\"{}\",\"{}\"]}}\n{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":\"{}\"}}",
        sh.to_hex(),
        old_st.to_hex(),
        new_st.to_hex()
    );
    let turn3 = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"blockchain.scripthash.subscribe\",\"params\":[\"{}\",null]}}\n{{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":null}}",
        sh.to_hex()
    );
    let (stream, _, _) = ChunkedStream::new(&[VER_14.as_bytes()], &[&turn2, &turn3]);
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert_eq!(client.subscribe_scripthash(sh).unwrap(), Some(new_st));
    assert!(client.drain_notifications().is_empty());
    client.ping().unwrap();
    assert_eq!(
        client.drain_notifications(),
        vec![Notification::ScriptHash {
            scripthash: sh,
            status: None,
        }]
    );
}

#[test]
fn malformed_unsubscribe_ack_poisons_and_drops_stream() {
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0x12]);
    let (s1, _, d1) = ChunkedStream::new(
        &[VER_142.as_bytes()],
        &[
            r#"{"jsonrpc":"2.0","id":2,"result":null}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":"yes"}"#,
        ],
    );
    let mut c1 =
        ElectrumClient::from_stream(s1, Duration::from_secs(2), ElectrumLimits::default()).unwrap();
    assert_eq!(c1.subscribe_scripthash(sh).unwrap(), None);
    assert!(matches!(
        c1.unsubscribe_scripthash(sh),
        Err(ElectrumError::Protocol)
    ));
    assert!(c1.is_closed() && d1.load(Ordering::SeqCst));
    assert!(matches!(
        c1.unsubscribe_scripthash(sh),
        Err(ElectrumError::Closed)
    ));
}

#[test]
fn malformed_header_ack_poisons_and_drops_stream() {
    let (s2, _, d2) = ChunkedStream::new(
        &[VER_14.as_bytes()],
        &[r#"{"jsonrpc":"2.0","id":2,"result":42}"#],
    );
    let mut c2 =
        ElectrumClient::from_stream(s2, Duration::from_secs(2), ElectrumLimits::default()).unwrap();
    assert!(matches!(
        c2.subscribe_headers(),
        Err(ElectrumError::Protocol)
    ));
    assert!(c2.is_closed() && d2.load(Ordering::SeqCst));
}

#[test]
fn deadline_tcp_caps_write_chunks_and_slow_receiver_hits_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (_peer, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_millis(600));
    });
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
    let mut dtcp = DeadlineTcp::new(tcp);
    dtcp.set_write_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let first = dtcp.write(&vec![b'a'; 48 * 1024]).unwrap();
    assert!(first > 0 && first <= 16 * 1024);

    let mut wire = LineStream::new(dtcp, 1024);
    let started = Instant::now();
    let deadline = Instant::now() + Duration::from_millis(180);
    let err = wire.write_line_until(&vec![b'b'; 8 * 1024 * 1024], deadline);
    assert!(matches!(err, Err(ElectrumError::TimedOut)), "got {err:?}");
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(wire.is_closed() && wire.get_ref().is_none());
    server.join().unwrap();
}

#[test]
fn shutdown_drops_stream_immediately() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut tcp, _) = listener.accept().unwrap();
        let mut buf = [0u8; 256];
        let _ = tcp.read(&mut buf);
        let _ = tcp.write_all(VER_14.as_bytes());
    });
    let mut client =
        ElectrumClient::connect_plain(addr, ElectrumTimeouts::default(), ElectrumLimits::default())
            .unwrap();
    assert!(client.stream().is_some());
    let _ = client.shutdown();
    assert!(client.is_closed() && client.stream().is_none());
    server.join().unwrap();
}

fn spawn_delayed_second_reply(second: String) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = thread::spawn(move || {
        let (mut tcp, _) = listener.accept().unwrap();
        let mut buf = [0u8; 512];
        let _ = tcp.read(&mut buf);
        let _ = tcp.write_all(VER_14.as_bytes());
        let _ = tcp.read(&mut buf);
        thread::sleep(Duration::from_millis(120));
        let _ = tcp.write_all(second.as_bytes());
    });
    (addr, srv)
}

#[test]
fn get_transaction_and_broadcast_timeout_and_poison_client() {
    let txid = Txid::from_bytes([0x11; 32]);
    let reply_tx = "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":\"0200000000\"}\n".to_owned();
    let reply_bc = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":\"{}\"}}\n",
        txid.to_hex()
    );
    let timeouts = ElectrumTimeouts {
        connect: Duration::from_secs(2),
        request: Duration::from_millis(60),
    };
    for (idx, second) in [reply_tx, reply_bc].into_iter().enumerate() {
        let (addr, srv) = spawn_delayed_second_reply(second);
        let mut client =
            ElectrumClient::connect_plain(addr, timeouts, ElectrumLimits::default()).unwrap();
        let err = if idx == 0 {
            client.get_transaction(txid).unwrap_err()
        } else {
            client.broadcast(&[2, 0, 0, 0, 0], Some(txid)).unwrap_err()
        };
        assert!(matches!(err, ElectrumError::TimedOut), "got {err:?}");
        assert!(client.is_closed() && client.stream().is_none());
        srv.join().unwrap();
    }
}
