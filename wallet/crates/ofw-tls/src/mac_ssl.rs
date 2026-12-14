//! This module declares SecureTransport FFI and drives hardened TLS 1.2 handshakes on macOS.

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::ptr;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::mac_bridge::{check_deadline, OwnedBridge};
use crate::mac_cf::{
    cf_array_from_owned, cf_array_get, cf_array_len, cf_string_from_str, cf_string_to_string,
    CfMutRef, CfOwned, CfTypeRef, MacBool, CF_FALSE, CF_TRUE,
};
use crate::mac_io::{
    ssl_read_cb, ssl_write_cb, ERR_SEC_SUCCESS, ERR_SSL_INTERNAL, ERR_SSL_WOULD_BLOCK,
};
use crate::mac_trust::{verify_peer_trust, TofuStage, VerifiedTrust};
use crate::{TlsConfig, TlsError, TofuOutcome, TrustPolicy};

/// `SSLCipherSuite` is 16-bit on Apple Silicon macOS and 32-bit on Intel macOS (`CipherSuite.h`).
#[cfg(target_arch = "aarch64")]
pub(crate) type SslCipherSuite = u16;
#[cfg(not(target_arch = "aarch64"))]
pub(crate) type SslCipherSuite = u32;

const K_SSL_CLIENT_SIDE: i32 = 1;
const K_SSL_STREAM_TYPE: i32 = 0;
const K_TLS_PROTOCOL_12: i32 = 8;

const K_OPT_BREAK_ON_SERVER_AUTH: i32 = 0;
const K_OPT_BREAK_ON_CERT_REQUESTED: i32 = 1;
const K_OPT_FALSE_START: i32 = 3;
const K_OPT_ALLOW_SERVER_IDENTITY_CHANGE: i32 = 5;
const K_OPT_ALLOW_RENEGOTIATION: i32 = 8;
const K_OPT_ENABLE_SESSION_TICKETS: i32 = 9;

pub(crate) const ERR_SSL_CLOSED_GRACEFUL: i32 = -9805;
const ERR_SSL_PEER_AUTH_COMPLETED: i32 = -9841;
const ERR_SSL_CLIENT_CERT_REQUESTED: i32 = -9842;

/// Session options enforcing server-auth break, no Keychain prompts and no resumption.
const SESSION_OPTIONS: [(i32, MacBool); 6] = [
    (K_OPT_BREAK_ON_SERVER_AUTH, CF_TRUE),
    (K_OPT_BREAK_ON_CERT_REQUESTED, CF_TRUE),
    (K_OPT_FALSE_START, CF_FALSE),
    (K_OPT_ALLOW_SERVER_IDENTITY_CHANGE, CF_FALSE),
    (K_OPT_ALLOW_RENEGOTIATION, CF_FALSE),
    (K_OPT_ENABLE_SESSION_TICKETS, CF_FALSE),
];

/// Six PFS AEAD ECDHE TLS 1.2 cipher suites allowed on macOS SecureTransport.
const ALLOWED_CIPHERS: [SslCipherSuite; 6] = [
    0xC02B, // TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256
    0xC02C, // TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384
    0xCCA9, // TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256
    0xC02F, // TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256
    0xC030, // TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384
    0xCCA8, // TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256
];

type SslReadFunc = unsafe extern "C" fn(*const c_void, *mut c_void, *mut usize) -> i32;
type SslWriteFunc = unsafe extern "C" fn(*const c_void, *const c_void, *mut usize) -> i32;

#[link(name = "Security", kind = "framework")]
extern "C" {
    fn SSLCreateContext(alloc: CfTypeRef, side: i32, conn_type: i32) -> CfMutRef;
    fn SSLSetIOFuncs(ctx: CfMutRef, read_fn: SslReadFunc, write_fn: SslWriteFunc) -> i32;
    fn SSLSetConnection(ctx: CfMutRef, connection: *const c_void) -> i32;
    fn SSLSetPeerDomainName(ctx: CfMutRef, name: *const u8, len: usize) -> i32;
    fn SSLSetProtocolVersionMin(ctx: CfMutRef, version: i32) -> i32;
    fn SSLSetProtocolVersionMax(ctx: CfMutRef, version: i32) -> i32;
    fn SSLSetEnabledCiphers(ctx: CfMutRef, ciphers: *const SslCipherSuite, count: usize) -> i32;
    fn SSLSetSessionOption(ctx: CfMutRef, option: i32, value: MacBool) -> i32;
    fn SSLSetSessionTicketsEnabled(ctx: CfMutRef, enabled: MacBool) -> i32;
    fn SSLSetALPNProtocols(ctx: CfMutRef, protocols: CfTypeRef) -> i32;
    fn SSLCopyALPNProtocols(ctx: CfMutRef, protocols: *mut CfTypeRef) -> i32;
    fn SSLCopyPeerTrust(ctx: CfMutRef, trust: *mut CfTypeRef) -> i32;
    fn SSLHandshake(ctx: CfMutRef) -> i32;
    pub(crate) fn SSLRead(
        ctx: CfMutRef,
        data: *mut c_void,
        len: usize,
        processed: *mut usize,
    ) -> i32;
    pub(crate) fn SSLWrite(
        ctx: CfMutRef,
        data: *const c_void,
        len: usize,
        processed: *mut usize,
    ) -> i32;
    pub(crate) fn SSLGetBufferedReadSize(ctx: CfMutRef, buffer_size: *mut usize) -> i32;
    pub(crate) fn SSLClose(ctx: CfMutRef) -> i32;
}

/// Allocates and hardens a client `SSLContextRef` bound to the heap-pinned `io`.
pub(crate) fn create_client_context<S: Read + Write>(
    io: &OwnedBridge<S>,
    config: &TlsConfig<'_>,
) -> Result<CfOwned, TlsError> {
    // SAFETY: `SSLCreateContext` returns a `+1` retained `SSLContextRef` or null.
    let ctx = unsafe {
        CfOwned::from_owned(SSLCreateContext(
            ptr::null(),
            K_SSL_CLIENT_SIDE,
            K_SSL_STREAM_TYPE,
        ))
    }
    .ok_or(TlsError::Handshake {
        status: ERR_SSL_INTERNAL,
    })?;
    let conn_ptr = io.as_conn_ptr();
    // SAFETY: `ctx` is valid, callbacks match `IoBridge<S>`, and `io` outlives `ctx`.
    check_ssl(unsafe { SSLSetIOFuncs(ctx.as_mut_ptr(), ssl_read_cb::<S>, ssl_write_cb::<S>) })?;
    // SAFETY: `conn_ptr` stays at a fixed heap address until after `ctx` is released.
    check_ssl(unsafe { SSLSetConnection(ctx.as_mut_ptr(), conn_ptr) })?;
    configure_tls12_hardening(&ctx, config)?;
    Ok(ctx)
}

/// Locks TLS 1.2, six PFS AEAD suites, disabled resumption or renegotiation, SNI and ALPN.
fn configure_tls12_hardening(ctx: &CfOwned, config: &TlsConfig<'_>) -> Result<(), TlsError> {
    let raw = ctx.as_mut_ptr();
    // SAFETY: `ctx` is a newly created inactive `SSLContextRef`.
    unsafe {
        check_ssl(SSLSetProtocolVersionMin(raw, K_TLS_PROTOCOL_12))?;
        check_ssl(SSLSetProtocolVersionMax(raw, K_TLS_PROTOCOL_12))?;
        check_ssl(SSLSetEnabledCiphers(
            raw,
            ALLOWED_CIPHERS.as_ptr(),
            ALLOWED_CIPHERS.len(),
        ))?;
        for (opt, val) in SESSION_OPTIONS {
            check_ssl(SSLSetSessionOption(raw, opt, val))?;
        }
        check_ssl(SSLSetSessionTicketsEnabled(raw, CF_FALSE))?;
    }
    if let Some(sni) = config.server_name.sni_hostname() {
        // SAFETY: `sni` is a valid ASCII DNS hostname and `ctx` is inactive.
        check_ssl(unsafe { SSLSetPeerDomainName(raw, sni.as_ptr(), sni.len()) })?;
    }
    configure_alpn(ctx, &config.alpn)
}

/// Registers validated ALPN protocol names when `alpn` is non-empty.
fn configure_alpn(ctx: &CfOwned, alpn: &[String]) -> Result<(), TlsError> {
    if alpn.is_empty() {
        return Ok(());
    }
    let mut strings = Vec::with_capacity(alpn.len());
    for proto in alpn {
        strings.push(cf_string_from_str(proto).ok_or(TlsError::InvalidAlpn)?);
    }
    let array = cf_array_from_owned(&strings).ok_or(TlsError::InvalidAlpn)?;
    // SAFETY: `ctx` is inactive and `array` is a valid `CFArray` of `CFStringRef`.
    check_ssl(unsafe { SSLSetALPNProtocols(ctx.as_mut_ptr(), array.as_ptr()) })
}

/// Runs `SSLHandshake`, enforcing once-only server verification and ignoring client-cert prompts.
pub(crate) fn run_handshake<S: Read + Write>(
    ctx: &CfOwned,
    io: &mut OwnedBridge<S>,
    config: &TlsConfig<'_>,
    now_unix: u64,
    deadline: Option<Instant>,
) -> Result<VerifiedTrust, TlsError> {
    let mut verified: Option<VerifiedTrust> = None;
    let mut cert_requests = 0u8;
    loop {
        check_deadline(deadline)?;
        io.clear_last_error();
        // SAFETY: `ctx` is live, `io` outlives `ctx`, and no `&mut IoBridge<S>` is held across C.
        let status = unsafe { SSLHandshake(ctx.as_mut_ptr()) };
        io.rethrow_if_panicked();
        match status {
            ERR_SEC_SUCCESS => break,
            ERR_SSL_PEER_AUTH_COMPLETED if verified.is_none() => {
                check_deadline(deadline)?;
                verified = Some(verify_peer_from_ctx(ctx, config, now_unix)?);
                check_deadline(deadline)?;
            }
            ERR_SSL_CLIENT_CERT_REQUESTED if cert_requests < 2 => cert_requests += 1,
            _ => return Err(handshake_error(io, status)),
        }
    }
    verified.ok_or(TlsError::NoPeerCertificate)
}

/// Translates a failing handshake status into a sanitized I/O or handshake error.
fn handshake_error<S>(io: &mut OwnedBridge<S>, status: i32) -> TlsError {
    if let Some(err) = io.take_error() {
        return TlsError::Io(err);
    }
    if status == ERR_SSL_WOULD_BLOCK {
        return TlsError::Io(io::Error::from(io::ErrorKind::WouldBlock));
    }
    TlsError::Handshake { status }
}

/// Copies the peer `SecTrustRef` from `ctx` and runs `verify_peer_trust`.
fn verify_peer_from_ctx(
    ctx: &CfOwned,
    config: &TlsConfig<'_>,
    now_unix: u64,
) -> Result<VerifiedTrust, TlsError> {
    let mut raw_trust: CfTypeRef = ptr::null();
    // SAFETY: `ctx` is live and `raw_trust` receives a `+1` retained `SecTrustRef`.
    check_ssl(unsafe { SSLCopyPeerTrust(ctx.as_mut_ptr(), &mut raw_trust) })?;
    // SAFETY: `raw_trust` is a `+1` retained `SecTrustRef` (or null if peer sent no cert).
    let trust = unsafe { CfOwned::from_owned(raw_trust) }.ok_or(TlsError::NoPeerCertificate)?;
    verify_peer_trust(&trust, config, now_unix)
}

/// Copies and verifies the server-selected ALPN protocol against `offered`.
pub(crate) fn read_negotiated_alpn(
    ctx: &CfOwned,
    offered: &[String],
) -> Result<Option<String>, TlsError> {
    if offered.is_empty() {
        return Ok(None);
    }
    // `SSLCopyALPNProtocols` requires the output pointer to start as NULL (`SecureTransport.h`).
    let mut raw_arr: CfTypeRef = ptr::null();
    // SAFETY: `ctx` is live and `raw_arr` is initialized to null before the call.
    let status = unsafe { SSLCopyALPNProtocols(ctx.as_mut_ptr(), &mut raw_arr) };
    if status != ERR_SEC_SUCCESS || raw_arr.is_null() {
        return Ok(None);
    }
    // SAFETY: `raw_arr` is a `+1` retained `CFArrayRef` of `CFStringRef`.
    let arr = unsafe { CfOwned::from_owned(raw_arr) }.ok_or(TlsError::AlpnMismatch)?;
    verify_alpn_array(&arr, offered)
}

/// Validates that `arr` holds at most one protocol and that it matches `offered`.
pub(crate) fn verify_alpn_array(
    arr: &CfOwned,
    offered: &[String],
) -> Result<Option<String>, TlsError> {
    // SAFETY: `arr` is a valid `CFArrayRef`.
    let count = unsafe { cf_array_len(arr.as_ptr()) };
    if count == 0 {
        return Ok(None);
    }
    if count != 1 {
        return Err(TlsError::AlpnMismatch);
    }
    // SAFETY: `arr` has length 1, so index 0 is in bounds and holds a borrowed `CFStringRef`.
    let first = unsafe { cf_array_get(arr.as_ptr(), 0) }.ok_or(TlsError::AlpnMismatch)?;
    // SAFETY: `first` is a valid borrowed `CFStringRef` inside `arr`.
    let selected = unsafe { cf_string_to_string(first) }.ok_or(TlsError::AlpnMismatch)?;
    if offered.iter().any(|allowed| allowed == &selected) {
        Ok(Some(selected))
    } else {
        Err(TlsError::AlpnMismatch)
    }
}

/// Commits a staged first-use pin only after `SSLHandshake` completes `Finished`.
pub(crate) fn commit_tofu(
    stage: TofuStage,
    trust: &mut TrustPolicy<'_>,
) -> Result<TofuOutcome, TlsError> {
    match (stage, trust) {
        (TofuStage::NotApplicable, _) => Ok(TofuOutcome::NotApplicable),
        (TofuStage::Matched(pin), _) => Ok(TofuOutcome::Matched(pin)),
        (TofuStage::PendingFirstUse(pin), TrustPolicy::Tofu { target, store, .. }) => {
            store
                .record_first_use(target, pin)
                .map_err(TlsError::PinStore)?;
            Ok(TofuOutcome::PinnedFirstUse(pin))
        }
        (TofuStage::PendingFirstUse(_), _) => Err(TlsError::Handshake {
            status: ERR_SSL_INTERNAL,
        }),
    }
}

/// Resolves the verification clock from the explicit test override or the system clock.
pub(crate) fn resolve_verify_time(override_secs: Option<u64>) -> Result<u64, TlsError> {
    if let Some(secs) = override_secs {
        return Ok(secs);
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| TlsError::Handshake {
            status: ERR_SSL_INTERNAL,
        })
}

/// Converts a non-zero SecureTransport setup `OSStatus` into [`TlsError::Handshake`].
fn check_ssl(status: i32) -> Result<(), TlsError> {
    if status == ERR_SEC_SUCCESS {
        Ok(())
    } else {
        Err(TlsError::Handshake { status })
    }
}
