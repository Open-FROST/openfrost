//! This module frames Bitcoin Core JSON-RPC 2.0 requests and parses replies strictly.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use ofw_http::{exchange, HttpError, Request};
use ofw_json::{parse, Value};

use crate::{CoreRpcError, RpcAuth};

/// Maximum byte length of a Bitcoin Core wallet name accepted by [`encode_wallet_path`].
const MAX_WALLET_NAME_BYTES: usize = 64;

/// Maximum byte length of an HTTP `Host` header value.
const MAX_HOST_BYTES: usize = 255;

/// Uppercase hex digits used for RFC 3986 percent-encoding.
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// This opens a blocking stream for one HTTP JSON-RPC exchange.
pub trait Connector {
    /// This is the blocking stream passed to `ofw_http::exchange`.
    type Stream: Read + Write;

    /// `connect` opens one fresh stream to the Bitcoin Core endpoint.
    ///
    /// # Errors
    ///
    /// Connection or timeout failures return [`CoreRpcError::Http`].
    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError>;
}

/// This connects to a Bitcoin Core RPC socket over plain TCP with explicit timeouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpConnector {
    addr: SocketAddr,
    connect_timeout: Duration,
    io_timeout: Duration,
}

impl TcpConnector {
    /// `new` builds a TCP connector with non-zero connect and I/O timeouts.
    ///
    /// # Errors
    ///
    /// Zero timeouts return [`CoreRpcError::InvalidTarget`].
    pub fn new(
        addr: SocketAddr,
        connect_timeout: Duration,
        io_timeout: Duration,
    ) -> Result<Self, CoreRpcError> {
        if connect_timeout.is_zero() || io_timeout.is_zero() {
            return Err(CoreRpcError::InvalidTarget);
        }
        Ok(Self {
            addr,
            connect_timeout,
            io_timeout,
        })
    }
}

impl Connector for TcpConnector {
    type Stream = TcpStream;

    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError> {
        let stream = TcpStream::connect_timeout(&self.addr, self.connect_timeout)
            .map_err(HttpError::from)?;
        stream
            .set_read_timeout(Some(self.io_timeout))
            .map_err(HttpError::from)?;
        stream
            .set_write_timeout(Some(self.io_timeout))
            .map_err(HttpError::from)?;
        stream.set_nodelay(true).map_err(HttpError::from)?;
        Ok(stream)
    }
}

/// These limits bound HTTP headers, HTTP bodies, and JSON replies from Bitcoin Core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RpcLimits {
    /// These limits bound the HTTP response head and body.
    pub http: ofw_http::Limits,
    /// These limits bound the parsed JSON response size, value count, and depth.
    pub json: ofw_json::Limits,
}

impl RpcLimits {
    /// Default limits cap headers at 16 KiB, bodies at 4 MiB, 131,072 values, and depth 32.
    pub const DEFAULT: Self = Self {
        http: ofw_http::Limits {
            max_header_bytes: 16 * 1024,
            max_body_bytes: 4 * 1024 * 1024,
        },
        json: ofw_json::Limits {
            max_bytes: 4 * 1024 * 1024,
            max_values: 131_072,
            max_depth: 32,
        },
    };

    /// Small limits cap scalar and status calls at 64 KiB, 2,048 values, and depth 16.
    pub const SMALL: Self = Self {
        http: ofw_http::Limits {
            max_header_bytes: 16 * 1024,
            max_body_bytes: 64 * 1024,
        },
        json: ofw_json::Limits {
            max_bytes: 64 * 1024,
            max_values: 2_048,
            max_depth: 16,
        },
    };

    /// This takes the stricter limit of `self` and `bound` on every field.
    pub(crate) fn cap(self, bound: Self) -> Self {
        Self {
            http: ofw_http::Limits {
                max_header_bytes: self.http.max_header_bytes.min(bound.http.max_header_bytes),
                max_body_bytes: self.http.max_body_bytes.min(bound.http.max_body_bytes),
            },
            json: ofw_json::Limits {
                max_bytes: self.json.max_bytes.min(bound.json.max_bytes),
                max_values: self.json.max_values.min(bound.json.max_values),
                max_depth: self.json.max_depth.min(bound.json.max_depth),
            },
        }
    }
}

impl Default for RpcLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// `encode_wallet_path` percent-encodes `name` into `/wallet/<name>` per RFC 3986.
///
/// Unreserved bytes `[A-Za-z0-9-._~]` stay literal, and every other byte encodes as `%XX`.
///
/// # Errors
///
/// Empty names, `.` or `..`, and names longer than 64 bytes return
/// [`CoreRpcError::InvalidTarget`].
pub fn encode_wallet_path(name: &str) -> Result<String, CoreRpcError> {
    if name.is_empty() || name.len() > MAX_WALLET_NAME_BYTES || name == "." || name == ".." {
        return Err(CoreRpcError::InvalidTarget);
    }
    let mut out = String::with_capacity("/wallet/".len() + name.len() * 3);
    out.push_str("/wallet/");
    for byte in name.bytes() {
        if is_unreserved_uri(byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX_UPPER[usize::from(byte >> 4)]));
            out.push(char::from(HEX_UPPER[usize::from(byte & 0x0f)]));
        }
    }
    Ok(out)
}

/// This checks that `host` is a valid HTTP `Host` header value without userinfo or path marks.
pub(crate) fn validate_host(host: &str) -> Result<(), CoreRpcError> {
    let valid = !host.is_empty()
        && host.len() <= MAX_HOST_BYTES
        && host.bytes().all(|byte| byte.is_ascii_graphic())
        && !host.contains(['@', '/', '?', '#']);
    if valid {
        Ok(())
    } else {
        Err(CoreRpcError::InvalidTarget)
    }
}

/// This holds one serialized JSON-RPC request ready for [`send_rpc_once`].
pub(crate) struct RpcFrame<'a> {
    pub(crate) host: &'a str,
    pub(crate) path: &'a str,
    pub(crate) id: u64,
    pub(crate) body: Vec<u8>,
    pub(crate) limits: RpcLimits,
}

/// This sends one JSON-RPC request over a fresh connection and validates the reply strictly.
pub(crate) fn send_rpc_once<C: Connector>(
    connector: &mut C,
    auth: &RpcAuth,
    frame: RpcFrame<'_>,
) -> Result<Value, CoreRpcError> {
    let mut request = Request::new("POST", frame.host, frame.path);
    request
        .headers
        .push(("Content-Type".into(), "application/json".into()));
    request.body = frame.body;
    request.basic_auth(auth.user(), auth.password())?;
    let mut stream = connector.connect()?;
    let response = exchange(&mut stream, &request, frame.limits.http)?;
    drop(request);
    handle_http_response(response.status, &response.body, frame.id, frame.limits.json)
}

/// This maps HTTP status codes and enforces strict JSON-RPC framing on the response body.
fn handle_http_response(
    status: u16,
    body: &[u8],
    expected_id: u64,
    limits: ofw_json::Limits,
) -> Result<Value, CoreRpcError> {
    if status == 401 {
        return Err(CoreRpcError::Unauthorized);
    }
    if !matches!(status, 200 | 400 | 403 | 404 | 500) {
        return Err(CoreRpcError::InvalidResponse);
    }
    parse_rpc_reply(status, body, expected_id, limits)
}

/// This parses one JSON-RPC response object and rejects batches, bad ids, and mixed results.
fn parse_rpc_reply(
    status: u16,
    body: &[u8],
    expected_id: u64,
    limits: ofw_json::Limits,
) -> Result<Value, CoreRpcError> {
    let Value::Object(members) = parse(body, limits)? else {
        return Err(CoreRpcError::InvalidResponse);
    };
    let (id_val, result_val, error_val, has_method) = take_envelope_fields(members);
    if has_method {
        return Err(CoreRpcError::InvalidResponse);
    }
    verify_reply_id(id_val.as_ref(), expected_id)?;
    resolve_result_or_error(status, result_val, error_val)
}

/// This extracts `id`, `result`, `error`, and detects forbidden `method` fields in one pass.
fn take_envelope_fields(
    members: Vec<(String, Value)>,
) -> (Option<Value>, Option<Value>, Option<Value>, bool) {
    let (mut id, mut result, mut error, mut has_method) = (None, None, None, false);
    for (key, value) in members {
        match key.as_str() {
            "id" => id = Some(value),
            "result" => result = Some(value),
            "error" => error = Some(value),
            "method" => has_method = true,
            _ => {}
        }
    }
    (id, result, error, has_method)
}

/// This requires an exact unsigned integer `id` matching `expected_id`.
fn verify_reply_id(id_val: Option<&Value>, expected_id: u64) -> Result<(), CoreRpcError> {
    match id_val {
        Some(Value::Number(num)) if num.as_u64() == Some(expected_id) => Ok(()),
        _ => Err(CoreRpcError::IdMismatch),
    }
}

/// This enforces mutual exclusion between `result` and `error` and requires HTTP 200 on success.
fn resolve_result_or_error(
    status: u16,
    result_val: Option<Value>,
    error_val: Option<Value>,
) -> Result<Value, CoreRpcError> {
    let has_error = !matches!(error_val, None | Some(Value::Null));
    let has_result = !matches!(result_val, None | Some(Value::Null));
    if has_error && has_result {
        return Err(CoreRpcError::InvalidResponse);
    }
    if let Some(err_obj) = error_val.filter(|value| !matches!(value, Value::Null)) {
        return Err(parse_rpc_error_object(&err_obj)?);
    }
    if status != 200 {
        return Err(CoreRpcError::InvalidResponse);
    }
    result_val.ok_or(CoreRpcError::InvalidResponse)
}

/// This parses a JSON-RPC `error` object into a sanitized [`CoreRpcError::Rpc`].
fn parse_rpc_error_object(value: &Value) -> Result<CoreRpcError, CoreRpcError> {
    let code = match value.get("code") {
        Some(Value::Number(num)) => num.as_i64().ok_or(CoreRpcError::InvalidResponse)?,
        _ => return Err(CoreRpcError::InvalidResponse),
    };
    let message = match value.get("message") {
        Some(Value::String(text)) => text.as_str(),
        _ => return Err(CoreRpcError::InvalidResponse),
    };
    Ok(CoreRpcError::rpc(code, message))
}

/// This identifies RFC 3986 unreserved URI characters.
const fn is_unreserved_uri(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}
