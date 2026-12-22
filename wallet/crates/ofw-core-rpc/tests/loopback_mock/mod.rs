//! Real loopback TCP mock `bitcoind` HTTP JSON-RPC server for integration tests.

pub mod handlers;
mod sync_handlers;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use ofw_codec::base64;
use ofw_json::{parse, Limits, Value};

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
    pub next_result_override: Option<String>,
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

const MAX_MOCK_HEADER_BYTES: usize = 64 * 1024;
const MAX_MOCK_HEADERS: usize = 64;
const MAX_MOCK_BODY_BYTES: usize = 1024 * 1024;

pub(super) fn read_http_post(
    stream: impl Read,
) -> std::io::Result<(String, Option<String>, Vec<u8>)> {
    let mut reader = BufReader::new(stream);
    let mut remaining = MAX_MOCK_HEADER_BYTES;
    let start_line = read_bounded_line(&mut reader, &mut remaining)?;
    let path = start_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_owned();
    let (auth, content_len) = read_headers(&mut reader, &mut remaining)?;
    if content_len > MAX_MOCK_BODY_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "mock body too large",
        ));
    }
    let mut body = vec![0u8; content_len];
    reader.read_exact(&mut body)?;
    Ok((path, auth, body))
}

fn read_headers(
    reader: &mut BufReader<impl Read>,
    remaining: &mut usize,
) -> std::io::Result<(Option<String>, usize)> {
    let mut auth = None;
    let mut content_len = 0usize;
    let mut count = 0usize;
    loop {
        let line = read_bounded_line(reader, remaining)?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            return Ok((auth, content_len));
        }
        if count >= MAX_MOCK_HEADERS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "too many mock headers",
            ));
        }
        count += 1;
        parse_header_line(trimmed, &mut auth, &mut content_len)?;
    }
}

fn parse_header_line(
    trimmed: &str,
    auth: &mut Option<String>,
    content_len: &mut usize,
) -> std::io::Result<()> {
    let Some((name, value)) = trimmed.split_once(':') else {
        return Ok(());
    };
    if name.eq_ignore_ascii_case("authorization") {
        *auth = Some(value.trim().to_owned());
    } else if name.eq_ignore_ascii_case("content-length") {
        *content_len = value.trim().parse().map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "bad content-length")
        })?;
    }
    Ok(())
}

fn read_bounded_line(
    reader: &mut BufReader<impl Read>,
    remaining: &mut usize,
) -> std::io::Result<String> {
    let mut line = String::new();
    let read = reader
        .by_ref()
        .take(*remaining as u64)
        .read_line(&mut line)?;
    if read == 0 || !line.ends_with('\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "mock header line truncated or too large",
        ));
    }
    *remaining -= read;
    Ok(line)
}

fn write_http(stream: &mut TcpStream, status: &str, body: &str) {
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.flush();
}
