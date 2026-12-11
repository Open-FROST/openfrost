//! SecureTransport server-side FFI declarations for the offline test harness.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

/// Fault modes injected into server outgoing TLS records.
#[derive(Clone, Copy, Debug, Default)]
pub enum WireFault {
    #[default]
    None,
    AbortOnChangeCipherSpec,
    FlipFirstAppData,
    ChunkWrites(usize),
    CoalescePostHandshake,
}

/// Configuration for a single-connection loopback test TLS server.
#[derive(Clone, Debug, Default)]
pub struct ServerOpts {
    pub fault: WireFault,
    pub request_client_cert: bool,
    pub tls10_only: bool,
    pub capture_inbound: Option<Arc<Mutex<Vec<u8>>>>,
}

pub const K_SSL_SERVER_SIDE: i32 = 0;
pub const K_SSL_STREAM_TYPE: i32 = 0;
pub const K_TLS_PROTOCOL_10: i32 = 4;
pub const K_TLS_PROTOCOL_12: i32 = 8;
pub const K_TRY_AUTHENTICATE: i32 = 2;
pub const ERR_SEC_SUCCESS: i32 = 0;
pub const ERR_SEC_IO: i32 = -36;
pub const ERR_SSL_CLOSED_GRACEFUL: i32 = -9805;
pub const ERR_SSL_CLOSED_NO_NOTIFY: i32 = -9816;

pub type ReadFn = unsafe extern "C" fn(*const c_void, *mut c_void, *mut usize) -> i32;
pub type WriteFn = unsafe extern "C" fn(*const c_void, *const c_void, *mut usize) -> i32;

#[link(name = "Security", kind = "framework")]
extern "C" {
    pub fn SSLCreateContext(alloc: *const c_void, side: i32, conn_type: i32) -> *mut c_void;
    pub fn SSLSetIOFuncs(ctx: *mut c_void, read_fn: ReadFn, write_fn: WriteFn) -> i32;
    pub fn SSLSetConnection(ctx: *mut c_void, conn: *const c_void) -> i32;
    pub fn SSLSetCertificate(ctx: *mut c_void, certs: *const c_void) -> i32;
    pub fn SSLSetProtocolVersionMin(ctx: *mut c_void, ver: i32) -> i32;
    pub fn SSLSetProtocolVersionMax(ctx: *mut c_void, ver: i32) -> i32;
    pub fn SSLSetClientSideAuthenticate(ctx: *mut c_void, auth: i32) -> i32;
    pub fn SSLHandshake(ctx: *mut c_void) -> i32;
    pub fn SSLRead(ctx: *mut c_void, data: *mut c_void, len: usize, processed: *mut usize) -> i32;
    pub fn SSLWrite(
        ctx: *mut c_void,
        data: *const c_void,
        len: usize,
        processed: *mut usize,
    ) -> i32;
    pub fn SSLClose(ctx: *mut c_void) -> i32;
}

/// # Safety
///
/// `raw` must be an inactive `SSLContextRef` and `conn`/`certs` must remain valid for its lifetime.
pub unsafe fn configure_server_ctx(
    raw: *mut c_void,
    conn: *const c_void,
    read_cb: ReadFn,
    write_cb: WriteFn,
    certs: *const c_void,
    ver: i32,
    request_client_cert: bool,
) -> bool {
    // SAFETY: Caller upholds all pointer and lifecycle preconditions.
    unsafe {
        SSLSetIOFuncs(raw, read_cb, write_cb) == 0
            && SSLSetConnection(raw, conn) == 0
            && SSLSetCertificate(raw, certs) == 0
            && SSLSetProtocolVersionMin(raw, ver) == 0
            && SSLSetProtocolVersionMax(raw, ver) == 0
            && (!request_client_cert || SSLSetClientSideAuthenticate(raw, K_TRY_AUTHENTICATE) == 0)
    }
}
