//! Shared in-memory connector and fixtures for `ofw-core-rpc` integration tests.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};

use ofw_core_rpc::{AuthSource, Connector, CoreRpcClient, CoreRpcError, RpcAuth, RpcLimits};
use ofw_secret::Secret;

pub type CapturedRequests = Arc<Mutex<Vec<Vec<u8>>>>;

pub const SAMPLE_HASH: &str = "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f";

pub struct CannedStream {
    reply: io::Cursor<Vec<u8>>,
    captured: CapturedRequests,
    written: Vec<u8>,
}

impl Read for CannedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reply.read(buf)
    }
}

impl Write for CannedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for CannedStream {
    fn drop(&mut self) {
        self.captured
            .lock()
            .expect("captured lock")
            .push(std::mem::take(&mut self.written));
    }
}

pub struct CannedConnector {
    replies: VecDeque<Vec<u8>>,
    captured: CapturedRequests,
    pub on_connect: Option<Box<dyn FnMut(usize)>>,
    connects: usize,
}

impl CannedConnector {
    pub fn new(replies: Vec<Vec<u8>>) -> (Self, CapturedRequests) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let conn = Self {
            replies: replies.into(),
            captured: Arc::clone(&captured),
            on_connect: None,
            connects: 0,
        };
        (conn, captured)
    }
}

impl Connector for CannedConnector {
    type Stream = CannedStream;

    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError> {
        self.connects += 1;
        if let Some(hook) = self.on_connect.as_mut() {
            hook(self.connects);
        }
        let next = self.replies.pop_front().expect("queued reply");
        Ok(CannedStream {
            reply: io::Cursor::new(next),
            captured: Arc::clone(&self.captured),
            written: Vec::new(),
        })
    }
}

pub fn http_reply(status: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

pub fn static_client(
    replies: Vec<Vec<u8>>,
    limits: RpcLimits,
) -> (CoreRpcClient<CannedConnector>, CapturedRequests) {
    let pw = Secret::from_bytes(b"rpc-pass-secret");
    let auth = AuthSource::Static(RpcAuth::user_password("rpcuser", &pw).expect("valid auth"));
    let (conn, cap) = CannedConnector::new(replies);
    let client = CoreRpcClient::new(conn, "127.0.0.1:8332", auth, limits).expect("client");
    (client, cap)
}

#[allow(dead_code)]
pub fn chain_json(chain: &str, id: u64) -> String {
    format!(
        r#"{{"result":{{"chain":"{chain}","blocks":10,"headers":10,"bestblockhash":"{SAMPLE_HASH}","initialblockdownload":false,"pruned":false}},"error":null,"id":{id}}}"#
    )
}
