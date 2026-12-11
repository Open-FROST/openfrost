//! Deterministic in-memory framing, timeout and subscription multiplexing tests for `ofw-electrum`.

#![forbid(unsafe_code)]

mod support;

use std::time::Duration;

use ofw_electrum::{
    ElectrumClient, ElectrumError, ElectrumLimits, HeaderTip, Notification, StatusHash,
};
use support::{connect_with, hdr_push, sh_push, test_sh, MockStream, VERSION_OK};

#[test]
fn handshake_sends_openfrost_v14_and_rejects_wrong_version() {
    let mut ok = MockStream::new(13);
    ok.push_line(VERSION_OK);
    let client = connect_with(ok, ElectrumLimits::default());
    assert_eq!(client.server_version(), ("Fulcrum 1.9", "1.4"));
    assert_eq!(
        client.stream().written_text(),
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"server.version\",\"params\":[\"OpenFROST\",\"1.4\"]}\n"
    );
    assert!(client.stream().read_timeouts_set > 0);
    assert!(client.stream().write_timeouts_set > 0);

    let mut bad = MockStream::new(1);
    bad.push_line(r#"{"jsonrpc":"2.0","id":1,"result":["OldServer","1.3"]}"#);
    let err = ElectrumClient::from_stream(bad, Duration::from_secs(2), ElectrumLimits::default());
    assert!(matches!(err, Err(ElectrumError::Protocol)));
}

#[test]
fn oversized_line_refused_before_newline_without_reading_tail() {
    for chunk in [1usize, 13, 4096] {
        let mut stream = MockStream::new(chunk);
        stream.push_line(VERSION_OK);
        stream.push_raw(vec![b'a'; 64 * 1024]);
        let limits = ElectrumLimits {
            max_line_bytes: 128,
            ..ElectrumLimits::default()
        };
        let mut client = connect_with(stream, limits);
        assert!(matches!(client.ping(), Err(ElectrumError::FrameTooLarge)));
        assert!(client.is_closed());
        assert!(client.stream().bytes_read <= 4096 + VERSION_OK.len() + 1);
        assert!(matches!(client.ping(), Err(ElectrumError::Closed)));
    }
}

fn build_interleaved_stream(chunk: usize, st1: StatusHash, st2: StatusHash) -> MockStream {
    let sh = test_sh(7);
    let tip = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":{{"height":100,"hex":"{}"}}}}"#,
        "aa".repeat(80)
    );
    let mut stream = MockStream::new(chunk);
    stream.push_lines(&[
        VERSION_OK,
        &tip,
        r#"{"jsonrpc":"2.0","id":3,"result":null}"#,
        &sh_push(sh, Some(st1)),
        &hdr_push(101, 0xbb),
        &sh_push(sh, Some(st2)),
        r#"{"jsonrpc":"2.0","id":4,"result":[]}"#,
    ]);
    stream
}

fn run_interleaved_case(chunk: usize) {
    let sh = test_sh(7);
    let st1 = StatusHash::from_bytes([0x11; 32]);
    let st2 = StatusHash::from_bytes([0x22; 32]);
    let mut client = connect_with(
        build_interleaved_stream(chunk, st1, st2),
        ElectrumLimits::default(),
    );
    assert_eq!(client.subscribe_headers().unwrap().height, 100);
    assert_eq!(client.subscribe_scripthash(sh).unwrap(), None);
    assert!(client.list_unspent(sh).unwrap().is_empty());
    let notes = client.drain_notifications();
    assert_eq!(notes.len(), 3);
    assert!(matches!(
        notes[0],
        Notification::ScriptHash { scripthash, status } if scripthash == sh && status == Some(st1)
    ));
    assert_eq!(
        notes[1],
        Notification::Header(HeaderTip {
            height: 101,
            header: [0xbb; 80]
        })
    );
    assert!(matches!(
        notes[2],
        Notification::ScriptHash { scripthash, status } if scripthash == sh && status == Some(st2)
    ));
}

#[test]
fn interleaved_notifications_queue_in_order_under_chunking() {
    run_interleaved_case(1);
    run_interleaved_case(13);
}

#[test]
fn notification_flood_cut_off_poisons_client() {
    let sh = test_sh(1);
    let mut stream = MockStream::new(13);
    stream.push_lines(&[VERSION_OK, r#"{"jsonrpc":"2.0","id":2,"result":null}"#]);
    for _ in 0..3 {
        stream.push_line(&sh_push(sh, None));
    }
    let limits = ElectrumLimits {
        max_notifications_per_call: 2,
        ..ElectrumLimits::default()
    };
    let mut client = connect_with(stream, limits);
    client.subscribe_scripthash(sh).unwrap();
    assert!(matches!(
        client.ping(),
        Err(ElectrumError::TooManyNotifications)
    ));
    assert!(client.is_closed());
}

#[test]
fn notification_queue_capacity_cut_off_poisons_client() {
    let sh = test_sh(3);
    let mut stream = MockStream::new(13);
    stream.push_lines(&[
        VERSION_OK,
        r#"{"jsonrpc":"2.0","id":2,"result":null}"#,
        &sh_push(sh, None),
        &sh_push(sh, None),
        r#"{"jsonrpc":"2.0","id":3,"result":null}"#,
    ]);
    let limits = ElectrumLimits {
        max_queued_notifications: 1,
        ..ElectrumLimits::default()
    };
    let mut client = connect_with(stream, limits);
    client.subscribe_scripthash(sh).unwrap();
    assert!(matches!(
        client.ping(),
        Err(ElectrumError::TooManyNotifications)
    ));
    assert!(client.is_closed());
}

#[test]
fn unsolicited_scripthash_and_header_pushes_poison_client() {
    let mut sh_stream = MockStream::new(13);
    sh_stream.push_lines(&[VERSION_OK, &sh_push(test_sh(2), None)]);
    let mut c1 = connect_with(sh_stream, ElectrumLimits::default());
    assert!(matches!(
        c1.ping(),
        Err(ElectrumError::UnsolicitedSubscription)
    ));
    assert!(c1.is_closed());

    let mut hdr_stream = MockStream::new(13);
    hdr_stream.push_lines(&[VERSION_OK, &hdr_push(50, 0xcc)]);
    let mut c2 = connect_with(hdr_stream, ElectrumLimits::default());
    assert!(matches!(
        c2.ping(),
        Err(ElectrumError::UnsolicitedSubscription)
    ));
    assert!(c2.is_closed());
}

fn assert_poisoned_reply(reply: &str, check: fn(&ElectrumError) -> bool) {
    let mut stream = MockStream::new(13);
    stream.push_lines(&[VERSION_OK, reply]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    let err = client.ping().unwrap_err();
    assert!(check(&err), "unexpected error {err:?} for {reply}");
    assert!(client.is_closed());
}

#[test]
fn malformed_id_batch_mixed_result_and_server_request_poison_client() {
    let id_bad = |e: &ElectrumError| matches!(e, ElectrumError::IdMismatch);
    let proto = |e: &ElectrumError| matches!(e, ElectrumError::Protocol);
    assert_poisoned_reply(r#"{"jsonrpc":"2.0","id":99,"result":null}"#, id_bad);
    assert_poisoned_reply(r#"{"jsonrpc":"2.0","id":"2","result":null}"#, id_bad);
    assert_poisoned_reply(r#"{"jsonrpc":"2.0","id":null,"result":null}"#, id_bad);
    assert_poisoned_reply(r#"{"jsonrpc":"2.0","id":2.0,"result":null}"#, id_bad);
    assert_poisoned_reply(r#"[{"jsonrpc":"2.0","id":2,"result":null}]"#, |e| {
        matches!(e, ElectrumError::UnexpectedBatch)
    });
    assert_poisoned_reply(
        r#"{"jsonrpc":"2.0","id":2,"result":null,"error":{"code":-1,"message":"x"}}"#,
        proto,
    );
    assert_poisoned_reply(
        r#"{"jsonrpc":"2.0","id":2,"method":"blockchain.headers.subscribe","params":[]}"#,
        proto,
    );
}

#[test]
fn idle_poll_timeout_keeps_stream_open_while_mid_line_timeout_poisons() {
    let mut stream = MockStream::new(13);
    stream.push_line(VERSION_OK);
    stream.push_timeout();
    stream.push_line(r#"{"jsonrpc":"2.0","id":2,"result":null}"#);
    stream.push_raw(b"{\"jsonrpc\":\"2.0\"".to_vec());
    stream.push_timeout();
    let mut client = connect_with(stream, ElectrumLimits::default());

    assert_eq!(
        client.poll_notification(Duration::from_millis(50)).unwrap(),
        None
    );
    assert!(!client.is_closed());
    client.ping().unwrap();

    assert!(matches!(
        client.poll_notification(Duration::from_millis(50)),
        Err(ElectrumError::TimedOut)
    ));
    assert!(client.is_closed());
    assert!(matches!(client.ping(), Err(ElectrumError::Closed)));
}
