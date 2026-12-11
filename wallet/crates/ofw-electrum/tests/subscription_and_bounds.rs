//! Regression tests for subscription rollback/unsubscribe purging and UTXO or balance bounds.

#![forbid(unsafe_code)]

mod support;

use std::time::Duration;

use ofw_electrum::{
    ElectrumError, ElectrumLimits, Notification, ScriptBalance, StatusHash, MAX_MONEY,
};
use support::{connect_with, hdr_push, sh_push, test_sh, MockStream, VERSION_OK};

const TX_HEX: &str = "f4184fc596403b9d638783cf57adfe4c75c605f6356fbc91338530e9831e9e16";

#[test]
fn failed_subscribe_scripthash_purges_spoofed_interleaved_notifications() {
    let sh = test_sh(10);
    let st = StatusHash::from_bytes([0xaa; 32]);
    let mut stream = MockStream::new(13);
    stream.push_lines(&[
        VERSION_OK,
        &sh_push(sh, Some(st)),
        r#"{"jsonrpc":"2.0","id":2,"error":{"code":1,"message":"denied"}}"#,
        &sh_push(sh, Some(st)),
        r#"{"jsonrpc":"2.0","id":3,"result":123}"#,
    ]);
    stream.push_timeout();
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
    assert!(client.drain_notifications().is_empty());
    assert_eq!(
        client.poll_notification(Duration::from_millis(50)).unwrap(),
        None
    );
}

#[test]
fn failed_subscribe_headers_purges_spoofed_interleaved_notifications() {
    let mut stream = MockStream::new(13);
    stream.push_lines(&[
        VERSION_OK,
        &hdr_push(999, 0xee),
        r#"{"jsonrpc":"2.0","id":2,"error":{"code":1,"message":"denied"}}"#,
    ]);
    stream.push_timeout();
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
    stream.push_lines(&[
        VERSION_OK,
        r#"{"jsonrpc":"2.0","id":2,"result":null}"#,
        r#"{"jsonrpc":"2.0","id":3,"result":null}"#,
        &sh_push(sh_a, Some(st_a)),
        &sh_push(sh_b, Some(st_b)),
        r#"{"jsonrpc":"2.0","id":4,"result":null}"#,
        &sh_push(sh_a, Some(st_a)),
        r#"{"jsonrpc":"2.0","id":5,"result":true}"#,
    ]);
    let mut client = connect_with(stream, ElectrumLimits::default());
    client.subscribe_scripthash(sh_a).unwrap();
    client.subscribe_scripthash(sh_b).unwrap();
    client.ping().unwrap();
    assert!(client.unsubscribe_scripthash(sh_a).unwrap());
    assert_eq!(
        client.drain_notifications(),
        vec![Notification::ScriptHash {
            scripthash: sh_b,
            status: Some(st_b),
        }]
    );
}

#[test]
fn poison_clears_queued_notifications() {
    let sh = test_sh(30);
    let mut stream = MockStream::new(13);
    stream.push_lines(&[
        VERSION_OK,
        r#"{"jsonrpc":"2.0","id":2,"result":null}"#,
        &sh_push(sh, None),
        r#"{"jsonrpc":"2.0","id":3,"result":null}"#,
        r#"[{"jsonrpc":"2.0","id":4,"result":null}]"#,
    ]);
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
    stream.push_lines(&[VERSION_OK, &dup, &ok]);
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
    stream.push_lines(&[VERSION_OK, neg_net, &over_net, zero_net]);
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
