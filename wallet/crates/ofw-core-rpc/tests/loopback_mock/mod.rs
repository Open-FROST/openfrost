//! Real loopback TCP mock `bitcoind` HTTP JSON-RPC server for integration tests.

mod handlers;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use ofw_codec::base64;
use ofw_json::{parse, Limits, Value};

pub use handlers::{
    BROADCAST_TXID, PRUNED_BLOCK_HASH, PRUNED_TXID, SAMPLE_RAW_TX, UNPRUNED_BLOCK_HASH,
    UNPRUNED_TXID,
};

#[derive(Debug, Clone)]
pub struct RecordedRpc {
    pub path: String,
    pub method: String,
    pub params: Vec<Value>,
}

#[derive(Default)]
pub struct MockState {
    pub wallets: Vec<String>,
    pub overflow_utxos: bool,
    pub recorded: Vec<RecordedRpc>,
}

pub struct MockBitcoind {
    pub addr: SocketAddr,
    pub state: Arc<Mutex<MockState>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockBitcoind {
    pub fn start(cookie_line: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let expected_auth = format!("Basic {}", base64::encode(cookie_line.trim().as_bytes()));
        let state = Arc::new(Mutex::new(MockState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = spawn_server(
            listener,
            expected_auth,
            Arc::clone(&state),
            Arc::clone(&stop),
        );
        Self {
            addr,
            state,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for MockBitcoind {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_server(
    listener: TcpListener,
    expected_auth: String,
    state: Arc<Mutex<MockState>>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            serve_one(stream, &expected_auth, &state);
        }
    })
}

fn serve_one(mut stream: TcpStream, expected_auth: &str, state: &Arc<Mutex<MockState>>) {
    let Ok((path, auth, body)) = read_http_post(&mut stream) else {
        return;
    };
    if auth.as_deref() != Some(expected_auth) {
        write_http(&mut stream, "401 Unauthorized", "");
        return;
    }
    let Some((id, method, params)) = parse_request_body(&body) else {
        write_http(&mut stream, "400 Bad Request", "");
        return;
    };
    let mut guard = state.lock().expect("state lock");
    guard.recorded.push(RecordedRpc {
        path: path.clone(),
        method: method.clone(),
        params: params.clone(),
    });
    let (status, reply_body) = handlers::dispatch(&mut guard, &path, id, &method, &params);
    drop(guard);
    write_http(&mut stream, status, &reply_body);
}

fn parse_request_body(body: &[u8]) -> Option<(u64, String, Vec<Value>)> {
    let req = parse(body, Limits::default()).ok()?;
    let id = match req.get("id")? {
        Value::Number(n) => n.as_u64()?,
        _ => return None,
    };
    let method = match req.get("method")? {
        Value::String(s) => s.clone(),
        _ => return None,
    };
    let params = match req.get("params")? {
        Value::Array(items) => items.clone(),
        _ => return None,
    };
    Some((id, method, params))
}

fn read_http_post(stream: &mut TcpStream) -> std::io::Result<(String, Option<String>, Vec<u8>)> {
    let mut reader = BufReader::new(stream);
    let mut start_line = String::new();
    reader.read_line(&mut start_line)?;
    let path = start_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_owned();
    let (auth, content_len) = read_headers(&mut reader)?;
    let mut body = vec![0u8; content_len];
    reader.read_exact(&mut body)?;
    Ok((path, auth, body))
}

fn read_headers(
    reader: &mut BufReader<&mut TcpStream>,
) -> std::io::Result<(Option<String>, usize)> {
    let mut auth = None;
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            if name.eq_ignore_ascii_case("authorization") {
                auth = Some(value.trim().to_owned());
            } else if name.eq_ignore_ascii_case("content-length") {
                content_len = value.trim().parse().unwrap_or(0);
            }
        }
    }
    Ok((auth, content_len))
}

fn write_http(stream: &mut TcpStream, status: &str, body: &str) {
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.flush();
}
