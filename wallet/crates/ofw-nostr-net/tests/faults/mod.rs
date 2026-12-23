#![forbid(unsafe_code)]
use crate::{
    common::server::ServerTls,
    relay::{by, request, serve, text, upgrade},
};
use ofw_nostr::relay::{Client, Relay, MAX_FRAME};
use ofw_nostr_net::{connect, Error, Update, Worker, CONNECT_LIMIT, QUEUE_SIZE};
use ofw_tls::CertPin;
use std::{
    io::ErrorKind,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::sync_channel,
    },
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(4);
const UNSUPPORTED_DATA: u16 = 1003;
const TOO_BIG: u16 = 1009;

fn rejected(handler: impl FnOnce(&mut ServerTls) + Send + 'static, expected: Error) {
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        handler(tls);
    });
    let start = Instant::now();
    let mut worker = Worker::start(ep, move || start.elapsed()).unwrap();
    assert!(matches!(
        worker.recv_timeout(WAIT),
        Ok(Some(Update::Connected(_)))
    ));
    let result = worker.recv_timeout(WAIT);
    assert_eq!(result.err(), Some(expected));
    task.join().unwrap();
}

#[test]
fn binary_gets_unsupported_data() {
    rejected(
        |tls| {
            tls.write_all(b"\x82\x01x").unwrap();
            assert_eq!(request(tls, 8), UNSUPPORTED_DATA.to_be_bytes());
        },
        Error::Binary,
    );
}

#[test]
fn excessive_lengths_fail_before_the_payload_arrives() {
    for first in [false, true] {
        rejected(
            move |tls| {
                let mut head = if first {
                    vec![0x81, 127]
                } else {
                    vec![0x01, 1, b'a', 0x80, 127]
                };
                let size = MAX_FRAME as u64 + u64::from(first);
                head.extend_from_slice(&size.to_be_bytes());
                tls.write_all(&head).unwrap();
                assert_eq!(request(tls, 8), TOO_BIG.to_be_bytes());
            },
            Error::TooLarge,
        );
    }
}

#[test]
fn an_abrupt_drop_cannot_deliver_part_of_a_message() {
    rejected(
        |tls| {
            tls.write_all(b"\x81\x30[\"NOTICE\",\"x\"]").unwrap();
            tls.drop_without_close_notify();
        },
        Error::Io(ErrorKind::UnexpectedEof),
    );
}

#[test]
fn a_bad_reply_never_includes_relay_text_in_the_error() {
    rejected(
        |tls| text(tls, "untrusted response"),
        Error::Protocol(ofw_nostr::Error::Message),
    );
}

#[test]
fn mismatched_pin_cannot_reach_upgrade() {
    let (ep, task) = serve(|tls| {
        assert!(!matches!(tls.read_some(&mut [0]), Ok(1)));
    });
    let ep = ep.with_pin(CertPin::LeafSha256([0; 32]));
    assert!(matches!(connect(&ep, by()), Err(Error::Tls)));
    task.join().unwrap();
}

#[test]
fn silent_upgrade_is_unreachable_at_two_seconds() {
    let (release, hold) = sync_channel(1);
    let (ep, task) = serve(move |_| {
        let _ = hold.recv_timeout(WAIT);
    });
    let start = Instant::now();
    let result = connect(&ep, start + WAIT);
    let elapsed = start.elapsed();
    let _ = release.send(());
    task.join().unwrap();
    assert!(matches!(result, Err(Error::Unreachable)));
    assert!(
        elapsed >= CONNECT_LIMIT && elapsed < CONNECT_LIMIT + Duration::from_secs(1),
        "{elapsed:?}"
    );
}

#[test]
fn a_trickle_cannot_extend_the_deadline() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        for byte in b"\x81\x0e[\"NOTICE\",\"x\"]" {
            if tls.write_all(&[*byte]).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    let mut c = connect(&ep, by()).unwrap();
    let start = Instant::now();
    assert_eq!(
        c.read(start + Duration::from_millis(200)).err(),
        Some(Error::TimedOut)
    );
    assert!(start.elapsed() < Duration::from_millis(600));
    assert_eq!(c.read(by()).err(), Some(Error::Closed));
    task.join().unwrap();
}

#[test]
fn expired_operations_cannot_write_a_tls_alert_on_the_old_budget() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        // A graceful TLS close here would require a write past the new deadline.
        assert!(tls.read_some(&mut [0]).is_err());
    });
    let mut c = connect(&ep, by()).unwrap();
    assert_eq!(c.send(&"late".into(), Instant::now()), Err(Error::TimedOut));
    assert_eq!(c.read(by()).err(), Some(Error::Closed));
    task.join().unwrap();
}

#[test]
fn a_full_output_queue_preserves_replies_in_order() {
    let (written, ready) = sync_channel(1);
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        for n in 0..=QUEUE_SIZE {
            text(tls, &format!(r#"["NOTICE","{n}"]"#));
        }
        written.send(()).unwrap();
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let mut worker = Worker::start(ep, || Duration::ZERO).unwrap();
    ready.recv_timeout(WAIT).unwrap();
    thread::sleep(Duration::from_millis(100));
    assert!(matches!(
        worker.recv_timeout(WAIT),
        Ok(Some(Update::Connected(_)))
    ));
    for n in 0..=QUEUE_SIZE {
        let update = worker.recv_timeout(WAIT).unwrap();
        assert!(
            matches!(update,Some(Update::Reply(Relay::Notice(t))) if t.as_str()==n.to_string())
        );
    }
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn full_input_rejects_the_next_command_without_blocking() {
    let (unlock, gate) = sync_channel(1);
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        let _ = tls.read_some(&mut [0]);
    });
    let first = AtomicBool::new(true);
    let mut worker = Worker::start(ep, move || {
        if first.swap(false, Ordering::Relaxed) {
            gate.recv_timeout(WAIT).unwrap();
        }
        Duration::ZERO
    })
    .unwrap();
    let Some(Update::Connected(link)) = worker.recv_timeout(WAIT).unwrap() else {
        panic!("link")
    };
    for _ in 0..QUEUE_SIZE {
        link.send(Client::Close("sub"), WAIT).unwrap();
    }
    assert_eq!(link.send(Client::Close("sub"), WAIT), Err(Error::Full));
    worker.request_stop();
    unlock.send(()).unwrap();
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn an_oversized_send_still_installs_the_new_deadline() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        assert!(tls.read_some(&mut [0]).is_err());
    });
    let mut c = connect(&ep, by()).unwrap();
    let huge = "x".repeat(MAX_FRAME + 1).into();
    assert_eq!(c.send(&huge, Instant::now()), Err(Error::TimedOut));
    task.join().unwrap();
}

#[test]
fn a_peer_that_never_reads_cannot_hold_a_write() {
    let (release, hold) = sync_channel(1);
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        let _ = hold.recv_timeout(WAIT);
    });
    let mut c = connect(&ep, by()).unwrap();
    let frame = "x".repeat(MAX_FRAME).into();
    let start = Instant::now();
    let end = start + Duration::from_millis(300);
    let result = loop {
        if let Err(e) = c.send(&frame, end) {
            break e;
        }
    };
    let elapsed = start.elapsed();
    let _ = release.send(());
    task.join().unwrap();
    assert_eq!(result, Error::TimedOut);
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    assert_eq!(c.send(&frame, by()), Err(Error::Closed));
}
