//! This fuzz target feeds arbitrary bytes through `ofw_core_rpc::CoreRpcClient` into the
//! `listsinceblock`, `listtransactions`, `gettransaction`, `listdescriptors`, and `listunspent`
//! response parsers under both default and tight `RpcLimits`.

#![no_main]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};

use libfuzzer_sys::fuzz_target;
use ofw_core_rpc::{
    AuthSource, Connector, CoreRpcClient, CoreRpcError, CoreUtxo, ListedDescriptor, RpcAuth,
    RpcLimits, SinceBlock, TxCategory, Txid, WalletTxEntry, WalletTxRaw, MAX_MONEY,
};
use ofw_secret::Secret;

const SAMPLE_TXID_HEX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MAX_DERIVATION_INDEX: u32 = (1u32 << 31) - 1;
const LABEL_CANARY: &str = "ofw-redacted-label-canary";
const DESC_CANARY: &str = "ofw-redacted-desc-canary";

struct FuzzStream {
    reply: Vec<u8>,
    read_pos: usize,
    eof_reads: usize,
    max_eof: Arc<Mutex<usize>>,
}

impl Read for FuzzStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        assert!(self.read_pos <= self.reply.len());
        let rem = &self.reply[self.read_pos..];
        if rem.is_empty() {
            self.eof_reads += 1;
            let mut guard = self.max_eof.lock().expect("eof lock");
            *guard = (*guard).max(self.eof_reads);
            assert!(self.eof_reads <= 1);
            return Ok(0);
        }
        let n = buf.len().min(rem.len());
        buf[..n].copy_from_slice(&rem[..n]);
        self.read_pos += n;
        Ok(n)
    }
}

impl Write for FuzzStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FuzzConnector {
    reply: Option<Vec<u8>>,
    max_eof: Arc<Mutex<usize>>,
}

impl Connector for FuzzConnector {
    type Stream = FuzzStream;

    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError> {
        let reply = self.reply.take().unwrap_or_default();
        Ok(FuzzStream {
            reply,
            read_pos: 0,
            eof_reads: 0,
            max_eof: Arc::clone(&self.max_eof),
        })
    }
}

fn tight_limits() -> RpcLimits {
    RpcLimits {
        http: ofw_http::Limits {
            max_header_bytes: 512,
            max_body_bytes: 1024,
        },
        json: ofw_json::Limits {
            max_bytes: 1024,
            max_values: 128,
            max_depth: 8,
        },
    }
}

fn wrap_http_rpc(payload: &[u8]) -> (Vec<u8>, usize) {
    let mut body = Vec::with_capacity(payload.len() + 36);
    body.extend_from_slice(br#"{"result":"#);
    body.extend_from_slice(payload);
    body.extend_from_slice(br#","error":null,"id":1}"#);
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let body_len = body.len();
    let mut reply = head.into_bytes();
    reply.extend_from_slice(&body);
    (reply, body_len)
}

fn make_client(
    reply: Vec<u8>,
    limits: RpcLimits,
) -> (CoreRpcClient<FuzzConnector>, Arc<Mutex<usize>>) {
    let max_eof = Arc::new(Mutex::new(0));
    let conn = FuzzConnector {
        reply: Some(reply),
        max_eof: Arc::clone(&max_eof),
    };
    let pw = Secret::from_bytes(b"fuzz-pass");
    let auth = AuthSource::Static(RpcAuth::user_password("fuzz", &pw).expect("auth"));
    let client = CoreRpcClient::new(conn, "127.0.0.1:8332", auth, limits).expect("client");
    (client, max_eof)
}

fn assert_tx_entry_redacted(entry: &WalletTxEntry) {
    let mut mutated = entry.clone();
    mutated.label = Some(LABEL_CANARY.to_owned());
    assert_eq!(format!("{entry:?}"), format!("{mutated:?}"));
    mutated.address = None;
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(LABEL_CANARY));
    assert!(!formatted.contains("label:"));
}

fn assert_since_block_redacted(since: &SinceBlock) {
    let mut mutated = since.clone();
    for entry in mutated.transactions.iter_mut().chain(&mut mutated.removed) {
        entry.label = Some(LABEL_CANARY.to_owned());
    }
    assert_eq!(format!("{since:?}"), format!("{mutated:?}"));
    for entry in mutated.transactions.iter_mut().chain(&mut mutated.removed) {
        entry.address = None;
    }
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(LABEL_CANARY));
    assert!(!formatted.contains("label:"));
}

fn assert_descriptor_redacted(item: &ListedDescriptor) {
    let mut mutated = item.clone();
    mutated.desc = DESC_CANARY.to_owned();
    assert_eq!(format!("{item:?}"), format!("{mutated:?}"));
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(DESC_CANARY));
    assert!(!formatted.contains("desc:"));
}

fn assert_utxo_redacted(utxo: &CoreUtxo) {
    let mut mutated = utxo.clone();
    mutated.desc = Some(DESC_CANARY.to_owned());
    assert_eq!(format!("{utxo:?}"), format!("{mutated:?}"));
    mutated.address = None;
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(DESC_CANARY));
    assert!(!formatted.contains("desc:"));
}

fn check_tx_entry(entry: &WalletTxEntry) {
    let confirmed = entry.confirmations > 0;
    assert_eq!(entry.block_hash.is_some(), confirmed);
    assert_eq!(entry.block_height.is_some(), confirmed);
    assert!(entry.abandoned != Some(true) || entry.confirmations == 0);
    match entry.category {
        TxCategory::Orphan => assert!(entry.confirmations <= 0),
        TxCategory::Immature => assert!((1..=100).contains(&entry.confirmations)),
        TxCategory::Generate => assert!(entry.confirmations > 100),
        TxCategory::Send | TxCategory::Receive => {}
    }
    assert_tx_entry_redacted(entry);
}

fn check_since_block(since: &SinceBlock, include_removed: bool) {
    if !include_removed {
        assert!(since.removed.is_empty());
    }
    for entry in &since.transactions {
        check_tx_entry(entry);
    }
    for entry in &since.removed {
        check_tx_entry(entry);
    }
    assert_since_block_redacted(since);
}

fn check_tx_raw(raw: &WalletTxRaw, expected: Txid) {
    assert_eq!(raw.txid, expected);
    assert!(!raw.raw_tx.is_empty());
    let confirmed = raw.confirmations > 0;
    assert_eq!(raw.block_hash.is_some(), confirmed);
    assert_eq!(raw.block_height.is_some(), confirmed);
    assert!(raw.abandoned != Some(true) || raw.confirmations == 0);
}

fn check_descriptor(item: &ListedDescriptor) {
    assert!(!item.desc.is_empty());
    let ranged = item.desc.contains('*');
    assert_eq!(item.active, item.internal.is_some());
    assert!(!item.active || ranged);
    assert_eq!(item.range.is_some(), ranged);
    assert_eq!(item.next_index.is_some(), ranged);
    if let (Some((start, end)), Some(next)) = (item.range, item.next_index) {
        assert!(start <= end && end <= MAX_DERIVATION_INDEX);
        assert!(u64::from(next) >= u64::from(start));
        assert!(u64::from(next) <= u64::from(end) + 1);
    }
    assert_descriptor_redacted(item);
}

fn check_utxos(utxos: &[CoreUtxo]) {
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    for utxo in utxos {
        assert!(seen.insert((utxo.txid, utxo.vout)));
        total = total.checked_add(utxo.amount_sats).expect("sum");
        assert!(total <= MAX_MONEY);
        assert_utxo_redacted(utxo);
    }
}

fn check_cap<T>(res: Result<T, CoreRpcError>, over_cap: bool) -> Option<T> {
    assert!(!over_cap || res.is_err());
    res.ok()
}

fn run_since(client: &mut CoreRpcClient<FuzzConnector>, removed: bool, over_cap: bool) {
    let res = client.list_since_block("w", None, 1, removed, removed);
    if let Some(since) = check_cap(res, over_cap) {
        check_since_block(&since, removed);
    }
}

fn run_txs(client: &mut CoreRpcClient<FuzzConnector>, raw: bool, over_cap: bool) {
    if raw {
        let txid = Txid::from_hex(SAMPLE_TXID_HEX).expect("txid");
        if let Some(tx) = check_cap(client.get_wallet_transaction("w", txid), over_cap) {
            check_tx_raw(&tx, txid);
        }
    } else if let Some(list) = check_cap(client.list_transactions("w", 100, 0), over_cap) {
        list.iter().for_each(check_tx_entry);
    }
}

fn run_mode(client: &mut CoreRpcClient<FuzzConnector>, mode: u8, over_cap: bool) {
    match mode & 0x07 {
        0 => run_since(client, true, over_cap),
        1 => run_since(client, false, over_cap),
        2 => run_txs(client, false, over_cap),
        3 => run_txs(client, true, over_cap),
        4 | 5 => {
            if let Some(descs) = check_cap(client.list_descriptors("w"), over_cap) {
                descs.iter().for_each(check_descriptor);
            }
        }
        _ => {
            if let Some(utxos) = check_cap(client.list_unspent("w", 0, 9_999_999), over_cap) {
                check_utxos(&utxos);
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, payload)) = data.split_first() else {
        return;
    };
    let limits = if (mode & 0x40) == 0 {
        RpcLimits::DEFAULT
    } else {
        tight_limits()
    };
    let (reply, over_cap) = if (mode & 0x80) == 0 {
        let (wrapped, body_len) = wrap_http_rpc(payload);
        (wrapped, body_len > limits.http.max_body_bytes)
    } else {
        (payload.to_vec(), false)
    };
    let (mut client, max_eof) = make_client(reply, limits);
    run_mode(&mut client, mode, over_cap);
    assert!(*max_eof.lock().expect("eof lock") <= 1);
});
