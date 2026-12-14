//! Deterministic Electrum v1.4 RPC method parsing and bounds validation tests.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::time::Duration;

use ofw_codec::hex;
use ofw_electrum::{
    verify_merkle_root, ElectrumClient, ElectrumError, ElectrumLimits, ScriptBalance, ScriptHash,
    StatusHash, StreamTimeout, Txid, MAX_HEADERS_PER_CALL, MAX_MONEY,
};

struct ScriptedStream {
    ready: VecDeque<u8>,
    turns: VecDeque<Vec<u8>>,
}

impl ScriptedStream {
    fn from_turns(turns: &[&[&str]]) -> Self {
        let mut queue = VecDeque::new();
        for group in turns {
            let mut bytes = Vec::new();
            for line in *group {
                bytes.extend_from_slice(line.as_bytes());
                bytes.push(b'\n');
            }
            queue.push_back(bytes);
        }
        Self {
            ready: VecDeque::new(),
            turns: queue,
        }
    }

    fn from_lines(lines: &[&str]) -> Self {
        let turns: Vec<Vec<u8>> = lines
            .iter()
            .map(|line| {
                let mut bytes = line.as_bytes().to_vec();
                bytes.push(b'\n');
                bytes
            })
            .collect();
        Self {
            ready: VecDeque::new(),
            turns: turns.into(),
        }
    }
}

impl Read for ScriptedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut count = 0;
        while count < buf.len() {
            let Some(byte) = self.ready.pop_front() else {
                break;
            };
            buf[count] = byte;
            count += 1;
        }
        Ok(count)
    }
}

impl Write for ScriptedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &byte in buf {
            if byte == b'\n' {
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

impl StreamTimeout for ScriptedStream {
    fn set_read_timeout(&mut self, _timeout: Option<Duration>) -> io::Result<()> {
        Ok(())
    }

    fn set_write_timeout(&mut self, _timeout: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
}

const VER: &str = r#"{"jsonrpc":"2.0","id":1,"result":["ElectrumX 1.16","1.4"]}"#;
const VER_142: &str = r#"{"jsonrpc":"2.0","id":1,"result":["ElectrumX 1.16","1.4.2"]}"#;
const TX_HEX: &str = "f4184fc596403b9d638783cf57adfe4c75c605f6356fbc91338530e9831e9e16";

fn client_from(lines: &[&str]) -> ElectrumClient<ScriptedStream> {
    ElectrumClient::from_stream(
        ScriptedStream::from_lines(lines),
        Duration::from_secs(2),
        ElectrumLimits::default(),
    )
    .unwrap()
}

#[test]
fn history_and_balance_parse_mempool_and_signed_unconfirmed() {
    let r2 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":[{{"tx_hash":"{TX_HEX}","height":-1,"fee":300}},{{"tx_hash":"{TX_HEX}","height":0}},{{"tx_hash":"{TX_HEX}","height":850000}}]}}"#
    );
    let r3 = r#"{"jsonrpc":"2.0","id":3,"result":{"confirmed":50000,"unconfirmed":-10000}}"#;
    let mut client = client_from(&[VER, &r2, r3]);
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0xaa]);
    let hist = client.get_history(sh).unwrap();
    assert_eq!(hist.len(), 3);
    assert_eq!((hist[0].height, hist[0].fee), (-1, Some(300)));
    assert_eq!((hist[1].height, hist[2].height), (0, 850_000));
    assert_eq!(
        client.get_balance(sh).unwrap(),
        ScriptBalance {
            confirmed_sats: 50_000,
            unconfirmed_sats: -10_000,
        }
    );
}

#[test]
fn block_headers_cap_and_non_poisoning_rpc_error() {
    let hdr_hex = "01".repeat(80);
    let r2 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":{{"count":1,"hex":"{hdr_hex}","max":2016}}}}"#
    );
    let r3 = r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"bad height"}}"#;
    let r4 = r#"{"jsonrpc":"2.0","id":4,"result":null}"#;
    let mut client = client_from(&[VER, &r2, r3, r4]);

    let chunk = client.block_headers(0, 1).unwrap();
    assert_eq!((chunk.count, chunk.headers.len(), chunk.max), (1, 1, 2016));
    assert!(matches!(
        client.block_headers(0, MAX_HEADERS_PER_CALL + 1),
        Err(ElectrumError::Protocol)
    ));
    assert!(matches!(
        client.ping(),
        Err(ElectrumError::Rpc { code: -32602, .. })
    ));
    assert!(!client.is_closed());
    client.ping().unwrap();
}

#[test]
fn utxos_reject_cumulative_max_money_overflow_and_history_rejects_below_minus_one() {
    let half_plus = MAX_MONEY / 2 + 1;
    let r2 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":[{{"tx_hash":"{TX_HEX}","tx_pos":0,"height":10,"value":{half_plus}}},{{"tx_hash":"{TX_HEX}","tx_pos":1,"height":10,"value":{half_plus}}}]}}"#
    );
    let r3 =
        format!(r#"{{"jsonrpc":"2.0","id":3,"result":[{{"tx_hash":"{TX_HEX}","height":-2}}]}}"#);
    let mut client = client_from(&[VER, &r2, &r3]);
    let sh = ScriptHash::from_script(&[0x00, 0x14, 0xbb]);
    assert!(matches!(
        client.list_unspent(sh),
        Err(ElectrumError::AmountOverflow)
    ));
    assert!(matches!(
        client.get_history(sh),
        Err(ElectrumError::Protocol)
    ));
}

#[test]
fn get_merkle_reverses_display_siblings_for_block_170_spv_check() {
    let tx0 = "b1fea52486ce0c62bb442b530a3f0132b826c74e473d1f2c220bfa78111c5082";
    let tx1 = Txid::from_hex(TX_HEX).unwrap();
    let r2 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":{{"block_height":170,"merkle":["{tx0}"],"pos":1}}}}"#
    );
    let b170_hdr: [u8; 80] = hex::decode(
        "0100000055bd840a78798ad0da853f68974f3d183e2bd1db6a842c1feecf222a00000000\
         ff104ccb05421ab93e63f8c3ce5c2c2e9dbb37de2764b3a3175c8166562cac7d51b96a49ffff001d283e9e70",
    )
    .unwrap()
    .try_into()
    .unwrap();
    let mut client = client_from(&[VER, &r2]);
    let proof = client.get_merkle(tx1, 170).unwrap();
    verify_merkle_root(&tx1, &proof, &b170_hdr).unwrap();
}

#[test]
fn get_transaction_estimate_fee_and_broadcast() {
    let txid = Txid::from_hex(TX_HEX).unwrap();
    let other_tx = "b1fea52486ce0c62bb442b530a3f0132b826c74e473d1f2c220bfa78111c5082";
    let r2 = r#"{"jsonrpc":"2.0","id":2,"result":"02000000deadbeef"}"#;
    let r3 = r#"{"jsonrpc":"2.0","id":3,"result":1e-05}"#;
    let r4 = r#"{"jsonrpc":"2.0","id":4,"result":-1}"#;
    let r5 = format!(r#"{{"jsonrpc":"2.0","id":5,"result":"{TX_HEX}"}}"#);
    let r6 = r#"{"jsonrpc":"2.0","id":6,"result":"bad-txns-inputs-missingorspent"}"#;
    let r7 = format!(r#"{{"jsonrpc":"2.0","id":7,"result":"{other_tx}"}}"#);
    let mut client = client_from(&[VER, r2, r3, r4, &r5, r6, &r7]);
    assert_eq!(
        client.get_transaction(txid).unwrap(),
        vec![0x02, 0x00, 0x00, 0x00, 0xde, 0xad, 0xbe, 0xef]
    );
    assert_eq!(client.estimate_fee(6).unwrap(), Some(1_000));
    assert_eq!(client.estimate_fee(2).unwrap(), None);
    assert_eq!(client.broadcast(&[0x02, 0x00], Some(txid)).unwrap(), txid);
    assert!(matches!(
        client.broadcast(&[0x02, 0x00], None),
        Err(ElectrumError::BroadcastRejected)
    ));
    assert!(matches!(
        client.broadcast(&[0x02, 0x00], Some(txid)),
        Err(ElectrumError::BroadcastRejected)
    ));
}

#[test]
fn unsubscribe_blocks_subsequent_scripthash_notifications() {
    let sh = ScriptHash::from_script(&[0x51, 0x20, 0x01]);
    let r2 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"result":"{}"}}"#,
        StatusHash::from_bytes([0x33; 32]).to_hex()
    );
    let r3 = r#"{"jsonrpc":"2.0","id":3,"result":true}"#;
    let r4 = format!(
        r#"{{"jsonrpc":"2.0","method":"blockchain.scripthash.subscribe","params":["{}",null]}}"#,
        sh.to_hex()
    );
    let stream = ScriptedStream::from_turns(&[&[VER_142], &[&r2], &[r3, &r4]]);
    let mut client =
        ElectrumClient::from_stream(stream, Duration::from_secs(2), ElectrumLimits::default())
            .unwrap();
    assert!(client.subscribe_scripthash(sh).unwrap().is_some());
    assert!(client.unsubscribe_scripthash(sh).unwrap());
    assert!(matches!(
        client.poll_notification(Duration::from_millis(50)),
        Err(ElectrumError::UnsolicitedSubscription)
    ));
    assert!(client.is_closed());
}
