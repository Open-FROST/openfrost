//! Regression tests for subscription rollback/unsubscribe purging and UTXO or balance bounds.

#![forbid(unsafe_code)]

mod support;

use std::io;
use std::time::Duration;

use ofw_electrum::{
    ElectrumError, ElectrumLimits, Notification, ScriptBalance, ScriptHash, StatusHash, Txid,
    MAX_MONEY,
};
use ofw_tls::TlsError;
use support::{
    connect_with, hdr_push, sh_push, test_sh, MockStream, ReadEvent, VERSION_142, VERSION_OK,
};

const TX_HEX: &str = "f4184fc596403b9d638783cf57adfe4c75c605f6356fbc91338530e9831e9e16";

#[test]
fn failed_subscribe_scripthash_ignores_premature_and_poisons_on_malformed_ack() {
    let sh = test_sh(10);
    let st = StatusHash::from_bytes([0xaa; 32]);
    let push = sh_push(sh, Some(st));
    let mut stream = MockStream::new(13);
    stream.push_turn(&[VERSION_OK]);
    stream.push_turn(&[
        &push,
        r#"{"jsonrpc":"2.0","id":2,"error":{"code":1,"message":"denied"}}"#,
    ]);
    stream.push_turn(&[&push, r#"{"jsonrpc":"2.0","id":3,"result":123}"#]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    assert!(matches!(
        client.subscribe_scripthash(sh),
        Err(ElectrumError::Rpc { code: 1, .. })
    ));
    assert!(!client.is_closed());
    assert!(client.drain_notifications().is_empty());
    assert!(matches!(
        client.subscribe_scripthash(sh),
        Err(ElectrumError::Protocol)
    ));
    assert!(client.is_closed());
    assert!(client.drain_notifications().is_empty());
    assert!(matches!(
        client.poll_notification(Duration::from_millis(50)),
        Err(ElectrumError::Closed)
    ));
}

#[test]
fn failed_subscribe_headers_ignores_premature_notifications() {
    let push = hdr_push(999, 0xee);
    let mut stream = MockStream::new(13);
    stream.push_turn(&[VERSION_OK]);
    stream.push_turn_events(vec![
        MockStream::line_event(&push),
        MockStream::line_event(r#"{"jsonrpc":"2.0","id":2,"error":{"code":1,"message":"denied"}}"#),
        ReadEvent::Timeout,
    ]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    assert!(matches!(
        client.subscribe_headers(),
        Err(ElectrumError::Rpc { code: 1, .. })
    ));
    assert!(!client.is_closed());
    assert!(client.drain_notifications().is_empty());
    assert_eq!(
        client.poll_notification(Duration::from_millis(50)).unwrap(),
        None
    );
}

#[test]
fn unsubscribe_purges_queued_and_interleaved_entries_for_removed_scripthash() {
    let (sh_a, sh_b) = (test_sh(20), test_sh(21));
    let (st_a, st_b) = (
        StatusHash::from_bytes([0x11; 32]),
        StatusHash::from_bytes([0x22; 32]),
    );
    let mut stream = MockStream::new(13);
    stream.push_turn(&[VERSION_142]);
    stream.push_turn(&[r#"{"jsonrpc":"2.0","id":2,"result":null}"#]);
    stream.push_turn(&[r#"{"jsonrpc":"2.0","id":3,"result":null}"#]);
    stream.push_turn(&[
        &sh_push(sh_a, Some(st_a)),
        &sh_push(sh_b, Some(st_b)),
        r#"{"jsonrpc":"2.0","id":4,"result":null}"#,
    ]);
    stream.push_turn(&[
        &sh_push(sh_a, Some(st_a)),
        r#"{"jsonrpc":"2.0","id":5,"result":true}"#,
    ]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    client.subscribe_scripthash(sh_a).unwrap();
    client.subscribe_scripthash(sh_b).unwrap();
    client.ping().unwrap();
    assert!(client.unsubscribe_scripthash(sh_a).unwrap());
    let expected = Notification::ScriptHash {
        scripthash: sh_b,
        status: Some(st_b),
    };
    assert_eq!(client.drain_notifications(), vec![expected]);
}

#[test]
fn poison_clears_queued_notifications() {
    let sh = test_sh(30);
    let mut stream = MockStream::new(13);
    stream.push_turn(&[VERSION_OK]);
    stream.push_turn(&[r#"{"jsonrpc":"2.0","id":2,"result":null}"#]);
    stream.push_turn(&[
        &sh_push(sh, None),
        r#"{"jsonrpc":"2.0","id":3,"result":null}"#,
    ]);
    stream.push_turn(&[r#"[{"jsonrpc":"2.0","id":4,"result":null}]"#]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    client.subscribe_scripthash(sh).unwrap();
    client.ping().unwrap();
    assert!(matches!(client.ping(), Err(ElectrumError::UnexpectedBatch)));
    assert!(client.is_closed());
    assert!(client.drain_notifications().is_empty());
}

#[test]
fn list_unspent_rejects_duplicate_outpoints_and_allows_distinct_vouts() {
    let sh = test_sh(40);
    let dup = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":[{{"tx_hash":"{TX_HEX}","tx_pos":0,"height":10,"value":1000}},{{"tx_hash":"{TX_HEX}","tx_pos":0,"height":10,"value":1000}}]}}"#
    );
    let ok = format!(
        r#"{{"jsonrpc":"2.0","id":3,"result":[{{"tx_hash":"{TX_HEX}","tx_pos":0,"height":10,"value":1000}},{{"tx_hash":"{TX_HEX}","tx_pos":1,"height":10,"value":2000}}]}}"#
    );
    let mut stream = MockStream::new(13);
    stream.push_turn(&[VERSION_OK]);
    stream.push_turn(&[&dup]);
    stream.push_turn(&[&ok]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    assert!(matches!(
        client.list_unspent(sh),
        Err(ElectrumError::Protocol)
    ));
    let utxos = client.list_unspent(sh).unwrap();
    assert_eq!(utxos.len(), 2);
}

#[test]
fn get_balance_enforces_net_total_within_zero_to_max_money() {
    let sh = test_sh(50);
    let neg_net = r#"{"jsonrpc":"2.0","id":2,"result":{"confirmed":0,"unconfirmed":-100000}}"#;
    let over_net = format!(
        r#"{{"jsonrpc":"2.0","id":3,"result":{{"confirmed":{MAX_MONEY},"unconfirmed":{MAX_MONEY}}}}}"#
    );
    let zero_net = r#"{"jsonrpc":"2.0","id":4,"result":{"confirmed":50000,"unconfirmed":-50000}}"#;
    let mut stream = MockStream::new(13);
    stream.push_turn(&[VERSION_OK]);
    stream.push_turn(&[neg_net]);
    stream.push_turn(&[&over_net]);
    stream.push_turn(&[zero_net]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    assert!(matches!(
        client.get_balance(sh),
        Err(ElectrumError::AmountOverflow)
    ));
    assert!(matches!(
        client.get_balance(sh),
        Err(ElectrumError::AmountOverflow)
    ));
    assert_eq!(
        client.get_balance(sh).unwrap(),
        ScriptBalance {
            confirmed_sats: 50_000,
            unconfirmed_sats: -50_000,
        }
    );
}

#[test]
fn oversized_hashes_and_timeout_error_conversions_hold() {
    let oversized = "aa".repeat(128);
    assert!(matches!(
        ScriptHash::from_hex(&oversized),
        Err(ElectrumError::Protocol)
    ));
    assert!(matches!(
        Txid::from_hex(&oversized),
        Err(ElectrumError::Protocol)
    ));
    assert!(matches!(
        StatusHash::from_hex(&oversized),
        Err(ElectrumError::Protocol)
    ));
    assert!(matches!(
        ElectrumError::from(io::Error::from(io::ErrorKind::TimedOut)),
        ElectrumError::TimedOut
    ));
    assert!(matches!(
        ElectrumError::from(io::Error::from(io::ErrorKind::WouldBlock)),
        ElectrumError::TimedOut
    ));
    assert!(matches!(
        ElectrumError::from(TlsError::Handshake { status: -9853 }),
        ElectrumError::TimedOut
    ));
}

#[test]
fn header_bounds_and_merkle_empty_branch_pos_are_rejected() {
    let bad_chunk = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":{{"count":2,"hex":"{}","max":1}}}}"#,
        "00".repeat(160)
    );
    let zero_max = r#"{"jsonrpc":"2.0","id":3,"result":{"count":0,"hex":"","max":0}}"#;
    let bad_merkle = r#"{"jsonrpc":"2.0","id":4,"result":{"block_height":10,"merkle":[],"pos":1}}"#;
    let mut stream = MockStream::new(64);
    stream.push_turn(&[VERSION_OK]);
    stream.push_turn(&[&bad_chunk]);
    stream.push_turn(&[zero_max]);
    stream.push_turn(&[bad_merkle]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    assert!(matches!(
        client.block_headers(u64::MAX, 2),
        Err(ElectrumError::Protocol)
    ));
    assert!(matches!(
        client.block_headers(0, 2),
        Err(ElectrumError::Protocol)
    ));
    assert!(matches!(
        client.block_headers(0, 0),
        Err(ElectrumError::Protocol)
    ));
    assert!(matches!(
        client.get_merkle(Txid::from_bytes([1u8; 32]), 10),
        Err(ElectrumError::InvalidMerkleProof)
    ));
}

#[test]
fn poll_notification_zero_wait_drains_buffered_line_without_poisoning() {
    let ack = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":{{"height":60,"hex":"{}"}}}}"#,
        "dd".repeat(80)
    );
    let push = hdr_push(61, 0xee);
    let coalesced = format!("{ack}\n{push}");
    let mut stream = MockStream::new(1024);
    stream.push_turn(&[VERSION_OK]);
    stream.push_turn(&[&coalesced]);
    stream.push_turn(&[r#"{"jsonrpc":"2.0","id":3,"result":null}"#]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    assert_eq!(client.subscribe_headers().unwrap().height, 60);
    let note = client.poll_notification(Duration::ZERO).unwrap();
    assert!(matches!(note, Some(Notification::Header(tip)) if tip.height == 61));
    assert!(!client.is_closed());
    client.ping().unwrap();
}
