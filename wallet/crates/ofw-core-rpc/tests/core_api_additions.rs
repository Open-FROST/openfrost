//! Regression tests for `get_block_hash`, RBF conflict metadata, and `wallet_delta_sats`.

#![forbid(unsafe_code)]

mod common;

use common::{http_reply, static_client};
use ofw_core_rpc::{BlockHash, CoreRpcError, FeeMode, RpcLimits, Txid};

const ASYM_HASH: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
const REPL_TXID: &str = "1f1e1d1c1b1a191817161514131211100f0e0d0c0b0a09080706050403020100";
const CONF_TXID: &str = "fedcba98765432100123456789abcdeffedcba98765432100123456789abcdef";
const RAW_HEX: &str = "020000000100";

#[test]
fn get_block_hash_decodes_internal_byte_order_and_validates_height() {
    let ok = format!(r#"{{"result":"{ASYM_HASH}","error":null,"id":1}}"#);
    let bad = r#"{"result":123,"error":null,"id":2}"#;
    let (mut cli, cap) = static_client(
        vec![http_reply("200 OK", &ok), http_reply("200 OK", bad)],
        RpcLimits::DEFAULT,
    );
    let hash = cli.get_block_hash(800_000).unwrap();
    let expected: [u8; 32] = core::array::from_fn(|i| 31u8 - i as u8);
    assert_eq!(hash, BlockHash::from_internal_bytes(expected));
    assert_eq!(hash.as_internal_bytes(), &expected);
    assert!(matches!(
        cli.get_block_hash(800_001),
        Err(CoreRpcError::InvalidResponse)
    ));
    assert!(matches!(
        cli.get_block_hash(i32::MAX as u64 + 1),
        Err(CoreRpcError::InvalidTarget)
    ));
    let req1 = String::from_utf8(cap.lock().unwrap()[0].clone()).unwrap();
    assert!(req1.contains(r#""method":"getblockhash","params":[800000]"#));
}

#[test]
fn wallet_tx_raw_parses_rbf_conflicts_trusted_and_computes_wallet_delta() {
    let txid = Txid::from_hex(ASYM_HASH).unwrap();
    let repl = Txid::from_hex(REPL_TXID).unwrap();
    let conf = Txid::from_hex(CONF_TXID).unwrap();
    let body = format!(
        r#"{{"result":{{"txid":"{ASYM_HASH}","amount":-0.00100000,"fee":-0.00000500,"confirmations":0,"hex":"{RAW_HEX}","replaced_by_txid":"{REPL_TXID}","walletconflicts":["{REPL_TXID}","{CONF_TXID}"],"trusted":false}},"error":null,"id":1}}"#
    );
    let (mut cli, _) = static_client(vec![http_reply("200 OK", &body)], RpcLimits::DEFAULT);
    let raw = cli.get_wallet_transaction("w", txid).unwrap();
    assert_eq!(raw.amount_sats, -100_000);
    assert_eq!(raw.fee_sats, Some(-500));
    assert_eq!(raw.wallet_delta_sats(), Some(-100_500));
    assert_eq!(raw.replaced_by_txid, Some(repl));
    assert_eq!(raw.wallet_conflicts, vec![repl, conf]);
    assert_eq!(raw.trusted, Some(false));
}

#[test]
fn list_transactions_parses_rbf_conflicts_trusted_and_rejects_bad_types() {
    let repl = Txid::from_hex(REPL_TXID).unwrap();
    let ok = format!(
        r#"{{"result":[{{"txid":"{ASYM_HASH}","category":"send","amount":-0.001,"fee":-0.000005,"confirmations":0,"time":1700000000,"replaced_by_txid":"{REPL_TXID}","walletconflicts":["{REPL_TXID}"],"trusted":true}}],"error":null,"id":1}}"#
    );
    let bad_trusted = format!(
        r#"{{"result":[{{"txid":"{ASYM_HASH}","category":"send","amount":-0.001,"confirmations":0,"time":1700000000,"trusted":"yes"}}],"error":null,"id":2}}"#
    );
    let bad_conflicts = format!(
        r#"{{"result":[{{"txid":"{ASYM_HASH}","category":"send","amount":-0.001,"confirmations":0,"time":1700000000,"walletconflicts":["not-hex"]}}],"error":null,"id":3}}"#
    );
    let replies = vec![
        http_reply("200 OK", &ok),
        http_reply("200 OK", &bad_trusted),
        http_reply("200 OK", &bad_conflicts),
    ];
    let (mut cli, _) = static_client(replies, RpcLimits::DEFAULT);
    let entries = cli.list_transactions("w", 10, 0).unwrap();
    assert_eq!(entries[0].replaced_by_txid, Some(repl));
    assert_eq!(entries[0].wallet_conflicts, vec![repl]);
    assert_eq!(entries[0].trusted, Some(true));
    assert!(matches!(
        cli.list_transactions("w", 10, 0),
        Err(CoreRpcError::InvalidResponse)
    ));
    assert!(matches!(
        cli.list_transactions("w", 10, 0),
        Err(CoreRpcError::InvalidResponse)
    ));
}

#[test]
fn estimate_smart_fee_rejects_contradictory_errors_or_zero_blocks() {
    let both =
        r#"{"result":{"feerate":0.00010000,"errors":["bad"],"blocks":2},"error":null,"id":1}"#;
    let zero_blocks = r#"{"result":{"feerate":0.00010000,"blocks":0},"error":null,"id":2}"#;
    let (mut cli, _) = static_client(
        vec![
            http_reply("200 OK", both),
            http_reply("200 OK", zero_blocks),
        ],
        RpcLimits::DEFAULT,
    );
    assert!(matches!(
        cli.estimate_smart_fee(2, FeeMode::Conservative),
        Err(CoreRpcError::InvalidResponse)
    ));
    assert!(matches!(
        cli.estimate_smart_fee(2, FeeMode::Conservative),
        Err(CoreRpcError::InvalidResponse)
    ));
}
