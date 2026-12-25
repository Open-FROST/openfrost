//! Measure compact Core replies and exercise the limits through the HTTP client.

#![forbid(unsafe_code)]

mod common;

use common::{http_reply, static_client, SAMPLE_HASH};
use ofw_core_rpc::{CoreRpcError, RpcLimits};
use ofw_http::HttpError;
use ofw_json::ErrorKind;

const MIB: usize = 1024 * 1024;
const HISTORY_BYTES: usize = 64 * MIB;
const HISTORY_VALUES: usize = 1 << 21;
const ORDINARY_BYTES: usize = 10 * MIB;
const ORDINARY_VALUES: usize = 1 << 18;
const ADDRESS: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const DESC: &str = "tr([deadbeef/86h/0h/0h]xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ/0/*)#abcd1234";

#[derive(Clone, Copy, Debug)]
enum Listing {
    Since,
    Unspent,
}

const LISTINGS: [Listing; 2] = [Listing::Since, Listing::Unspent];

impl Listing {
    fn entry(self, index: usize) -> String {
        match self {
            Self::Since => format!(
                r#"{{"address":"{ADDRESS}","category":"receive","amount":0.00001000,"label":"","vout":0,"parent_descs":["{DESC}"],"confirmations":12,"blockhash":"{SAMPLE_HASH}","blockheight":850000,"blockindex":157,"blocktime":1720000000,"txid":"{index:064x}","wtxid":"{index:064x}","walletconflicts":[],"mempoolconflicts":[],"time":1720000000,"timereceived":1720000001,"bip125-replaceable":"no","abandoned":false}}"#
            ),
            Self::Unspent => format!(
                r#"{{"txid":"{index:064x}","vout":0,"address":"{ADDRESS}","label":"","scriptPubKey":"5120{SAMPLE_HASH}","amount":0.00001000,"confirmations":12,"spendable":false,"solvable":true,"desc":"rawtr({SAMPLE_HASH})#abcd1234","parent_descs":["{DESC}"],"safe":true}}"#
            ),
        }
    }

    fn body(self, entries: &str) -> String {
        let result = match self {
            Self::Since => format!(r#"{{"transactions":[{entries}],"lastblock":"{SAMPLE_HASH}"}}"#),
            Self::Unspent => format!("[{entries}]"),
        };
        format!(r#"{{"result":{result},"error":null,"id":1}}"#)
    }

    fn read(self, reply: Vec<u8>, limits: RpcLimits) -> Result<usize, CoreRpcError> {
        let (mut c, _) = static_client(vec![reply], limits);
        match self {
            Self::Since => c
                .list_since_block("w", None, 1, false, true)
                .map(|b| b.transactions.len()),
            Self::Unspent => c.list_unspent("w", 0, 999).map(|v| v.len()),
        }
    }
}

fn values(body: &str) -> usize {
    (1..=body.len())
        .find(|&max_values| {
            let limits = ofw_json::Limits {
                max_values,
                ..Default::default()
            };
            ofw_json::parse(body.as_bytes(), limits).is_ok()
        })
        .expect("valid JSON")
}

#[test]
fn measure_history_entries_with_the_parser() {
    // Keep the examples in the sync protocol in step with these fixtures.
    for (kind, expected) in [
        (Listing::Since, (744, 21, 90_078)),
        (Listing::Unspent, (599, 14, 111_848)),
    ] {
        let entry = kind.entry(1);
        let empty = kind.body("");
        let bytes = entry.len();
        let count = values(&entry);
        let limits = RpcLimits::default();
        let budget = limits.http.max_body_bytes.min(limits.json.max_bytes);
        let by_bytes = (budget - empty.len() + 1) / (bytes + 1);
        let by_values = (limits.json.max_values - values(&empty)) / count;
        let capacity = by_bytes.min(by_values);
        println!("{kind:?} {bytes} bytes, {count} values, {capacity} entries");
        assert_eq!((bytes, count, capacity), expected);
        assert_eq!(
            (budget, limits.json.max_values),
            (HISTORY_BYTES, HISTORY_VALUES)
        );
    }
}

fn large_history(kind: Listing) {
    const ENTRIES: usize = 20_000;
    let entries = (1..=ENTRIES)
        .map(|n| kind.entry(n))
        .collect::<Vec<_>>()
        .join(",");
    let body = kind.body(&entries);
    assert!(body.len() > ORDINARY_BYTES);
    assert!(values(&kind.entry(1)) * ENTRIES > ORDINARY_VALUES);
    let reply = http_reply("200 OK", &body);
    assert_eq!(kind.read(reply, RpcLimits::DEFAULT).unwrap(), ENTRIES);
}

#[test]
fn since_block_accepts_large_wallet_history() {
    large_history(Listing::Since);
}

#[test]
fn unspent_accepts_large_wallet_history() {
    large_history(Listing::Unspent);
}

fn declared(bytes: usize) -> Vec<u8> {
    format!("HTTP/1.1 200 OK\r\nContent-Length: {bytes}\r\n\r\n").into_bytes()
}

#[test]
fn history_has_a_fixed_byte_limit_even_with_a_larger_caller_limit() {
    let mut limits = RpcLimits::DEFAULT;
    limits.http.max_body_bytes = HISTORY_BYTES + 1;
    for kind in LISTINGS {
        assert!(matches!(
            kind.read(declared(HISTORY_BYTES + 1), limits),
            Err(CoreRpcError::Http(HttpError::BodyTooLarge))
        ));
    }
}

#[test]
fn stricter_caller_limits_apply_to_both_history_calls() {
    for kind in LISTINGS {
        let body = kind.body(&kind.entry(1));
        let reply = || http_reply("200 OK", &body);
        let mut http = RpcLimits::DEFAULT;
        http.http.max_body_bytes = body.len() - 1;
        assert!(matches!(
            kind.read(reply(), http),
            Err(CoreRpcError::Http(HttpError::BodyTooLarge))
        ));
        let mut json = RpcLimits::DEFAULT;
        json.json.max_bytes = body.len() - 1;
        let mut count = RpcLimits::DEFAULT;
        count.json.max_values = values(&body) - 1;
        for limits in [json, count] {
            assert!(
                matches!(kind.read(reply(), limits), Err(CoreRpcError::Json(e)) if e.kind == ErrorKind::TooLarge)
            );
        }
    }
}

#[test]
fn paged_transactions_keep_the_ordinary_caps() {
    let (mut c, _) = static_client(vec![declared(ORDINARY_BYTES + 1)], RpcLimits::DEFAULT);
    assert!(matches!(
        c.list_transactions("w", 1, 0),
        Err(CoreRpcError::Http(HttpError::BodyTooLarge))
    ));
    let body = format!(r#"{{"result":[{}0],"id":1}}"#, "0,".repeat(ORDINARY_VALUES));
    let (mut c, _) = static_client(vec![http_reply("200 OK", &body)], RpcLimits::DEFAULT);
    assert!(matches!(
        c.list_transactions("w", 1, 0),
        Err(CoreRpcError::Json(e)) if e.kind == ErrorKind::TooLarge
    ));
}

#[test]
fn history_rejects_excess_values_even_with_a_larger_caller_limit() {
    let mut limits = RpcLimits::DEFAULT;
    limits.json.max_values = HISTORY_VALUES * 2;
    let body = format!(r#"{{"result":[{}0],"id":1}}"#, "0,".repeat(HISTORY_VALUES));
    let result = Listing::Unspent.read(http_reply("200 OK", &body), limits);
    assert!(matches!(result, Err(CoreRpcError::Json(e)) if e.kind == ErrorKind::TooLarge));
}
