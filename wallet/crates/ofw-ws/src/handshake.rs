//! This module runs the opening handshake (RFC 6455 section 4.1).

use std::io::{Read, Write};

use sha1::{Digest, Sha1};

use crate::frame::read_exact;
use crate::{Limits, WebSocket, WsError};

/// RFC 6455 appends this GUID to the client's key before it hashes the key.
const ACCEPT_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// The client's key is this many random bytes, in base64.
const KEY_BYTES: usize = 16;
/// The server's response head may be at most this long, in bytes.
const MAX_HEAD: usize = 64 * 1024;
/// A blank line ends the response head.
const END_OF_HEAD: &[u8] = b"\r\n\r\n";

/// `accept_key` is the `Sec-WebSocket-Accept` a server must send for the client's `key`.
///
/// It is the base64 of the SHA-1 of `key` followed by RFC 6455's GUID.
pub fn accept_key(key: &str) -> String {
    let digest = Sha1::new()
        .chain_update(key)
        .chain_update(ACCEPT_GUID)
        .finalize();
    ofw_codec::base64::encode(&digest)
}

/// `connect` runs the opening handshake over `stream`, and gives the connection.
///
/// `stream` is already open to the server, as a `TcpStream` or a TLS stream. `host` is the
/// request's `Host`, with a port if the URL names one, and `path` is the URL's path and query.
/// Both must be visible ASCII, and `path` must start with `/`. The request offers no extension or
/// subprotocol. The handshake reads the response head a byte at a time, up to 64 KiB, so a frame
/// the server sends right after the head stays in the stream for [`WebSocket::read`].
///
/// The response head must use CRLF line ends. A reason phrase or a header value may hold bytes
/// past ASCII, which HTTP allows, but no control character other than a tab. A
/// `Sec-WebSocket-Extensions` or `Sec-WebSocket-Protocol` header fails the handshake, even with
/// an empty value, and so does a second `Upgrade` or `Sec-WebSocket-Accept` header.
///
/// `connect` keeps no clock. It writes the request and then reads the head, so the stream must
/// bound each write, flush and read by the time left until one deadline from the caller, as the
/// [crate docs](crate) explain. The head is read a byte at a time, so a fixed read timeout bounds
/// the wait for each byte, not for the whole head. Without a deadline, a server that sends its
/// head one byte a minute holds `connect` for as long as it likes. A timeout error from the
/// stream ends `connect` with [`WsError::Io`].
///
/// # Errors
///
/// A host or path a request can't carry, or a response that isn't a WebSocket upgrade, gives
/// [`WsError::Handshake`]. A missing or wrong accept gives [`WsError::BadAccept`]. A failed read
/// or write, a timeout included, gives [`WsError::Io`]. If the key cannot be drawn,
/// [`WsError::Entropy`] is returned before sending the request.
pub fn connect<S: Read + Write>(
    stream: S,
    host: &str,
    path: &str,
    limits: Limits,
) -> Result<WebSocket<S>, WsError> {
    connect_with_random(stream, host, path, limits, ofw_os::random_bytes)
}

/// Run [`connect`] with a fallible CSPRNG for the handshake and every mask.
/// The source must fill the entire slice on success. Use an independent
/// source for retry jitter. A failed draw ends the connection.
pub fn connect_with_random<S: Read + Write, R: FnMut(&mut [u8]) -> std::io::Result<()>>(
    mut stream: S,
    host: &str,
    path: &str,
    limits: Limits,
    mut random: R,
) -> Result<WebSocket<S, R>, WsError> {
    check_target(host, path)?;
    let mut nonce = [0; KEY_BYTES];
    random(&mut nonce).map_err(|_| WsError::Entropy)?;
    let key = ofw_codec::base64::encode(&nonce);
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).map_err(WsError::Io)?;
    stream.flush().map_err(WsError::Io)?;
    let head = read_head(&mut stream)?;
    check_response(&head, &accept_key(&key))?;
    Ok(WebSocket::from_upgraded_with_random(stream, limits, random))
}

/// `failed` is a handshake error, for `reason`.
fn failed(reason: impl Into<String>) -> WsError {
    WsError::Handshake(reason.into())
}

/// `check_target` refuses a host or a path that could break the request line or add a header.
fn check_target(host: &str, path: &str) -> Result<(), WsError> {
    if host.is_empty() || !host.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(failed("the host must be visible ASCII, with no spaces"));
    }
    if !path.starts_with('/') || !path.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(failed(
            "the path must start with / and be visible ASCII, with no spaces",
        ));
    }
    Ok(())
}

/// `read_head` reads the response head up to its blank line, and not a byte past the line.
fn read_head<R: Read>(stream: &mut R) -> Result<Vec<u8>, WsError> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(END_OF_HEAD) {
        if head.len() == MAX_HEAD {
            return Err(failed("the server's response head is over 64 KiB"));
        }
        read_exact(stream, &mut byte)?;
        head.push(byte[0]);
    }
    Ok(head)
}

/// `check_response` checks that the head upgrades the connection to WebSocket with nothing
/// added, and accepts the client's key.
fn check_response(head: &[u8], accept: &str) -> Result<(), WsError> {
    let mut lines = split_lines(&head[..head.len() - END_OF_HEAD.len()]).into_iter();
    check_status(lines.next().unwrap_or_default())?;
    let mut upgrade = Upgrade::default();
    for line in lines {
        let (name, value) = header(line)?;
        upgrade.see(name, value, accept)?;
    }
    if !upgrade.websocket || !upgrade.connection {
        return Err(failed(
            "the server's response lacks Upgrade: websocket or Connection: Upgrade",
        ));
    }
    if !upgrade.accepted {
        return Err(WsError::BadAccept);
    }
    Ok(())
}

/// This records the headers of an upgrade that the response has shown so far.
#[derive(Default)]
struct Upgrade {
    websocket: bool,
    connection: bool,
    accepted: bool,
}

impl Upgrade {
    /// `see` checks one header, and fails on any header that breaks the upgrade.
    fn see(&mut self, name: &[u8], value: &[u8], accept: &str) -> Result<(), WsError> {
        let named = |wanted: &str| name.eq_ignore_ascii_case(wanted.as_bytes());
        if named("upgrade") {
            if self.websocket || !value.eq_ignore_ascii_case(b"websocket") {
                return Err(failed("the server sent a repeated or invalid Upgrade"));
            }
            self.websocket = true;
        } else if named("connection") {
            let mut tokens = value.split(|&byte| byte == b',').map(<[u8]>::trim_ascii);
            self.connection |= tokens.any(|token| token.eq_ignore_ascii_case(b"upgrade"));
        } else if named("sec-websocket-accept") {
            if self.accepted {
                return Err(failed("the server sent Sec-WebSocket-Accept twice"));
            }
            if value != accept.as_bytes() {
                return Err(WsError::BadAccept);
            }
            self.accepted = true;
        } else if named("sec-websocket-extensions") || named("sec-websocket-protocol") {
            let name = shown(name);
            return Err(failed(format!(
                "the server added {name}, which the client didn't offer"
            )));
        }
        Ok(())
    }
}

/// `split_lines` splits the head, without its blank line, at each CRLF. A bare CR or LF stays in
/// its line, where the checks refuse the byte.
fn split_lines(text: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.windows(2).position(|pair| pair == b"\r\n") {
        lines.push(&rest[..at]);
        rest = &rest[at + 2..];
    }
    lines.push(rest);
    lines
}

/// `check_status` checks the status line for HTTP/1.1 and status 101.
fn check_status(line: &[u8]) -> Result<(), WsError> {
    let malformed = || failed(format!("the server's status line is {:?}", shown(line)));
    let rest = line.strip_prefix(b"HTTP/1.1 ").ok_or_else(malformed)?;
    let (status, reason) = rest.split_at(rest.len().min(3));
    let reason_ok = match reason {
        [] => true,
        [space, text @ ..] => *space == b' ' && text.iter().all(|&byte| is_field_byte(byte)),
    };
    if status.len() != 3 || !status.iter().all(u8::is_ascii_digit) || !reason_ok {
        return Err(malformed());
    }
    if status != b"101" {
        let status = shown(status);
        return Err(failed(format!(
            "the server answered with status {status}, not 101"
        )));
    }
    Ok(())
}

/// `header` splits a header line into its name and its value, trimmed of spaces and tabs.
fn header(line: &[u8]) -> Result<(&[u8], &[u8]), WsError> {
    let malformed = || {
        failed(format!(
            "the server sent the malformed header line {:?}",
            shown(line)
        ))
    };
    let colon = line
        .iter()
        .position(|&byte| byte == b':')
        .ok_or_else(malformed)?;
    let (name, value) = (&line[..colon], &line[colon + 1..]);
    let token = |&byte: &u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
    let field = |&byte: &u8| is_field_byte(byte);
    if name.is_empty() || !name.iter().all(token) || !value.iter().all(field) {
        return Err(malformed());
    }
    Ok((name, value.trim_ascii()))
}

/// `is_field_byte` says whether a reason phrase or a header value may hold `byte`: a tab, a
/// space, visible ASCII, or a byte past ASCII (RFC 9110 section 5.5).
fn is_field_byte(byte: u8) -> bool {
    byte == b'\t' || !byte.is_ascii_control()
}

/// `shown` gives bytes from the server as text for an error, with any byte that isn't UTF-8
/// replaced.
fn shown(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
