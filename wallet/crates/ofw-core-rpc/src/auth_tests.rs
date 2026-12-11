//! These unit tests verify that raw cookie buffers and replaced credentials wipe on drop.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_secret::watch::{self, Wiped};
use ofw_secret::DropSnapshot;

use super::{RpcAuth, COOKIE_BUFFER_CAP};
use crate::CoreRpcError;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempCookie {
    path: PathBuf,
}

impl TempCookie {
    fn write(contents: &[u8]) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("ofw-core-rpc-unit-{}-{id}.cookie", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::write(&path, contents).expect("temporary cookie file writes");
        Self { path }
    }
}

impl Drop for TempCookie {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn assert_wiped_exact(wiped: &Wiped, expected_before: &[u8]) {
    assert_eq!(wiped.before(), expected_before);
    assert_eq!(
        wiped.after(),
        DropSnapshot {
            len: 0,
            bytes: vec![0; expected_before.len()],
        }
    );
}

fn assert_cookie_buffer_wiped(wiped: &Wiped, prefix: &[u8]) {
    assert_eq!(wiped.before().len(), COOKIE_BUFFER_CAP);
    assert_eq!(&wiped.before()[..prefix.len()], prefix);
    assert!(wiped.before()[prefix.len()..].iter().all(|&b| b == 0));
    assert_eq!(
        wiped.after(),
        DropSnapshot {
            len: 0,
            bytes: vec![0; COOKIE_BUFFER_CAP],
        }
    );
}

#[test]
fn cookie_read_wipes_raw_buffer_on_success() {
    let raw = b"__cookie__:0123456789abcdef0123456789abcdef\n";
    let file = TempCookie::write(raw);
    watch::take();

    let auth = RpcAuth::read_cookie_file(&file.path).expect("valid cookie loads");
    assert_eq!(auth.user(), b"__cookie__");
    assert_eq!(auth.password(), b"0123456789abcdef0123456789abcdef");

    let record = watch::take();
    assert_eq!(record.len(), 1);
    assert_cookie_buffer_wiped(&record[0], raw);
}

#[test]
fn cookie_read_wipes_raw_buffer_on_malformed_error() {
    let raw = b"secret-without-any-colon-separator\n";
    let file = TempCookie::write(raw);
    watch::take();

    let err = RpcAuth::read_cookie_file(&file.path).expect_err("colonless cookie fails");
    assert!(matches!(err, CoreRpcError::InvalidCookie));

    let record = watch::take();
    assert_eq!(record.len(), 1);
    assert_cookie_buffer_wiped(&record[0], raw);
}

#[test]
fn replace_from_cookie_file_wipes_previous_credentials() {
    let first = TempCookie::write(b"__cookie__:first-secret-token\n");
    let second = TempCookie::write(b"__cookie__:second-secret-token\n");

    let mut auth = RpcAuth::read_cookie_file(&first.path).expect("first cookie loads");
    watch::take();

    auth.replace_from_cookie_file(&second.path)
        .expect("cookie reload succeeds");
    assert_eq!(auth.user(), b"__cookie__");
    assert_eq!(auth.password(), b"second-secret-token");

    let record = watch::take();
    assert_eq!(record.len(), 3);
    assert_cookie_buffer_wiped(&record[0], b"__cookie__:second-secret-token\n");
    assert_wiped_exact(&record[1], b"__cookie__");
    assert_wiped_exact(&record[2], b"first-secret-token");
}

struct MockStream(std::io::Cursor<Vec<u8>>);

impl std::io::Read for MockStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl std::io::Write for MockStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct MockConn {
    replies: std::collections::VecDeque<Vec<u8>>,
    cookie_path: PathBuf,
}

impl crate::Connector for MockConn {
    type Stream = MockStream;

    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError> {
        if self.replies.len() == 2 {
            fs::write(&self.cookie_path, b"__cookie__:fresh-401-token\n").expect("rotate");
        }
        Ok(MockStream(std::io::Cursor::new(
            self.replies.pop_front().expect("queued reply"),
        )))
    }
}

fn regtest_ok_http(id: u64) -> Vec<u8> {
    let hash = "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f";
    let body = format!(
        r#"{{"result":{{"chain":"regtest","blocks":1,"headers":1,"bestblockhash":"{hash}","initialblockdownload":false,"pruned":false}},"error":null,"id":{id}}}"#
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[test]
fn client_401_cookie_reload_wipes_stale_auth_buffers() {
    let file = TempCookie::write(b"__cookie__:stale-401-token\n");
    let unauth = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".to_vec();
    let conn = MockConn {
        replies: std::collections::VecDeque::from([unauth, regtest_ok_http(2)]),
        cookie_path: file.path.clone(),
    };
    let auth = crate::AuthSource::CookieFile(file.path.clone());
    let mut client =
        crate::CoreRpcClient::new(conn, "127.0.0.1:18443", auth, crate::RpcLimits::DEFAULT)
            .expect("client");
    watch::take();
    let info = client
        .get_blockchain_info(crate::ChainNetwork::Regtest)
        .expect("ok");
    assert_eq!(info.blocks, 1);

    let record = watch::take();
    assert_eq!(record.len(), 4);
    assert_cookie_buffer_wiped(&record[0], b"__cookie__:stale-401-token\n");
    assert_cookie_buffer_wiped(&record[1], b"__cookie__:fresh-401-token\n");
    assert_wiped_exact(&record[2], b"__cookie__");
    assert_wiped_exact(&record[3], b"stale-401-token");
}

struct FailingWriteStream;

impl std::io::Read for FailingWriteStream {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

impl std::io::Write for FailingWriteStream {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct BrokenPipeConn;

impl crate::Connector for BrokenPipeConn {
    type Stream = FailingWriteStream;

    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError> {
        Ok(FailingWriteStream)
    }
}

#[test]
fn double_401_wipes_rejected_reloaded_cookie_credentials() {
    let file = TempCookie::write(b"__cookie__:stale-401-token\n");
    let unauth = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".to_vec();
    let conn = MockConn {
        replies: std::collections::VecDeque::from([unauth.clone(), unauth]),
        cookie_path: file.path.clone(),
    };
    let auth = crate::AuthSource::CookieFile(file.path.clone());
    let mut client =
        crate::CoreRpcClient::new(conn, "127.0.0.1:18443", auth, crate::RpcLimits::DEFAULT)
            .expect("client");
    watch::take();
    let err = client
        .get_blockchain_info(crate::ChainNetwork::Regtest)
        .expect_err("double 401 fails");
    assert!(matches!(err, CoreRpcError::Unauthorized));

    let record = watch::take();
    assert_eq!(record.len(), 6);
    assert_wiped_exact(&record[4], b"__cookie__");
    assert_wiped_exact(&record[5], b"fresh-401-token");
}

#[test]
fn broken_pipe_wipes_cached_cookie_credentials() {
    let file = TempCookie::write(b"__cookie__:pipe-secret-token\n");
    let auth = crate::AuthSource::CookieFile(file.path.clone());
    let mut client = crate::CoreRpcClient::new(
        BrokenPipeConn,
        "127.0.0.1:18443",
        auth,
        crate::RpcLimits::DEFAULT,
    )
    .expect("client");
    watch::take();
    let err = client
        .get_blockchain_info(crate::ChainNetwork::Regtest)
        .expect_err("broken pipe fails");
    assert!(matches!(err, CoreRpcError::Http(_)));

    let record = watch::take();
    assert_eq!(record.len(), 3);
    assert_cookie_buffer_wiped(&record[0], b"__cookie__:pipe-secret-token\n");
    assert_wiped_exact(&record[1], b"__cookie__");
    assert_wiped_exact(&record[2], b"pipe-secret-token");
}
