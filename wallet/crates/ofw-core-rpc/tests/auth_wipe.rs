//! Integration tests for RPC credential loading, validation, redaction, and secret wipes.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_core_rpc::{AuthSource, CoreRpcError, RpcAuth};
use ofw_secret::{DropSnapshot, Secret};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempFile {
    path: PathBuf,
}

impl TempFile {
    fn write(contents: &[u8]) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("ofw-core-rpc-it-{}-{id}.cookie", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::write(&path, contents).expect("temporary cookie file writes");
        Self { path }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[test]
fn user_password_validates_inputs_and_caller_secret_wipes() {
    let mut password = Secret::from_bytes(b"pass:with:colons and spaces");
    let hook = password.record_on_drop();
    let auth = RpcAuth::user_password("alice", &password).expect("valid credentials load");
    assert_eq!(auth.user(), b"alice");
    assert_eq!(auth.password(), b"pass:with:colons and spaces");
    drop(password);

    let snapshot = hook
        .lock()
        .expect("hook lock works")
        .take()
        .expect("caller password dropped");
    assert_eq!(
        snapshot,
        DropSnapshot {
            len: 0,
            bytes: vec![0; b"pass:with:colons and spaces".len()],
        }
    );
}

#[test]
fn user_password_refuses_empty_colon_and_control_bytes() {
    let valid_pw = Secret::from_bytes(b"hunter2");
    let empty_pw = Secret::from_bytes(b"");
    let ctrl_pw = Secret::from_bytes(b"bad\npass");

    assert!(matches!(
        RpcAuth::user_password("", &valid_pw),
        Err(CoreRpcError::InvalidAuth)
    ));
    assert!(matches!(
        RpcAuth::user_password("bad:user", &valid_pw),
        Err(CoreRpcError::InvalidAuth)
    ));
    assert!(matches!(
        RpcAuth::user_password("bad\ruser", &valid_pw),
        Err(CoreRpcError::InvalidAuth)
    ));
    assert!(matches!(
        RpcAuth::user_password("alice", &empty_pw),
        Err(CoreRpcError::InvalidAuth)
    ));
    assert!(matches!(
        RpcAuth::user_password("alice", &ctrl_pw),
        Err(CoreRpcError::InvalidAuth)
    ));
}

#[test]
fn cookie_file_accepts_crlf_colons_in_password_and_max_512_bytes() {
    let file = TempFile::write(b"__cookie__:abc:def\r\n");
    let auth = RpcAuth::read_cookie_file(&file.path).expect("cookie with colon in password loads");
    assert_eq!(auth.user(), b"__cookie__");
    assert_eq!(auth.password(), b"abc:def");

    let mut max_cookie = b"__cookie__:".to_vec();
    max_cookie.resize(512, b'a');
    let max_file = TempFile::write(&max_cookie);
    let max_auth = RpcAuth::read_cookie_file(&max_file.path).expect("512-byte cookie loads");
    assert_eq!(max_auth.password().len(), 512 - b"__cookie__:".len());
}

#[test]
fn cookie_file_refuses_oversized_empty_malformed_and_non_regular_paths() {
    let empty = TempFile::write(b"");
    let mut oversized = b"__cookie__:".to_vec();
    oversized.resize(513, b'x');
    let too_big = TempFile::write(&oversized);
    let no_colon = TempFile::write(b"no-colon-here\n");
    let empty_user = TempFile::write(b":secret\n");
    let empty_pass = TempFile::write(b"__cookie__:\n");
    let embedded_nl = TempFile::write(b"__cookie__:line1\nline2\n");

    for bad in [
        empty.path.as_path(),
        too_big.path.as_path(),
        no_colon.path.as_path(),
        empty_user.path.as_path(),
        empty_pass.path.as_path(),
        embedded_nl.path.as_path(),
        std::env::temp_dir().as_path(),
        Path::new("/dev/null"),
    ] {
        assert!(
            matches!(
                RpcAuth::read_cookie_file(bad),
                Err(CoreRpcError::InvalidCookie)
            ),
            "expected InvalidCookie for {}",
            bad.display()
        );
    }
}

#[test]
fn debug_and_display_redact_all_credential_bytes() {
    let secret_pw = Secret::from_bytes(b"super-secret-password-99");
    let auth = RpcAuth::user_password("secret-user-42", &secret_pw).expect("valid auth");
    let auth_dbg = format!("{auth:?} {auth:#?}");
    assert_eq!(auth_dbg, "RpcAuth(..) RpcAuth(..)");
    assert!(!auth_dbg.contains("secret-user-42"));
    assert!(!auth_dbg.contains("super-secret-password-99"));

    let source_static = AuthSource::Static(auth);
    let static_dbg = format!("{source_static:?} {source_static:#?}");
    assert!(!static_dbg.contains("secret-user-42"));
    assert!(!static_dbg.contains("super-secret-password-99"));

    let source_cookie = AuthSource::CookieFile(PathBuf::from("/private/secret-user/.cookie"));
    let cookie_dbg = format!("{source_cookie:?} {source_cookie:#?}");
    assert_eq!(cookie_dbg, "AuthSource(..) AuthSource(..)");

    let err = CoreRpcError::rpc(-1, "line1\r\n\x1b[31mline2\t\u{2603}");
    let rendered = format!("{err} {err:?}");
    assert!(!rendered.contains('\r'));
    assert!(!rendered.contains('\n'));
    assert!(!rendered.contains('\x1b'));
    assert!(!rendered.contains('\u{2603}'));
}

#[test]
fn rpc_error_message_truncates_to_160_printable_ascii_chars() {
    let long_raw = "A".repeat(400);
    let err = CoreRpcError::rpc(-32603, &long_raw);
    match err {
        CoreRpcError::Rpc { code, message } => {
            assert_eq!(code, -32603);
            assert_eq!(message.len(), 160);
            assert!(message.bytes().all(|b| b == b' ' || b.is_ascii_graphic()));
        }
        other => panic!("unexpected error variant: {other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn cookie_file_refuses_symlinks_and_fifos() {
    let target = TempFile::write(b"__cookie__:symlink-target-secret\n");
    let link_id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let link = std::env::temp_dir().join(format!(
        "ofw-core-rpc-link-{}-{link_id}",
        std::process::id()
    ));
    std::os::unix::fs::symlink(&target.path, &link).expect("symlink creates");
    let link_res = RpcAuth::read_cookie_file(&link);
    let _ = fs::remove_file(&link);
    assert!(matches!(link_res, Err(CoreRpcError::InvalidCookie)));

    let fifo_id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let fifo = std::env::temp_dir().join(format!(
        "ofw-core-rpc-fifo-{}-{fifo_id}",
        std::process::id()
    ));
    let status = std::process::Command::new("/usr/bin/mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(status.success());
    let fifo_res = RpcAuth::read_cookie_file(&fifo);
    let _ = fs::remove_file(&fifo);
    assert!(matches!(fifo_res, Err(CoreRpcError::InvalidCookie)));
}
