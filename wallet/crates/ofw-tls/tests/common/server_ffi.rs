//! SecureTransport server-side FFI declarations and raw-pointer I/O bridge for offline tests.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::ptr::NonNull;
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

pub struct ServerBridge {
    pub tcp: TcpStream,
    pub fault: WireFault,
    pub flipped: bool,
    pub coalescing: bool,
    pub staged: Vec<u8>,
    pub capture_inbound: Option<Arc<Mutex<Vec<u8>>>>,
}

/// Owns a heap-allocated `ServerBridge` via a raw pointer to avoid `Box` aliasing UB across FFI.
pub struct OwnedServerBridge(NonNull<ServerBridge>);

impl OwnedServerBridge {
    pub fn new(bridge: ServerBridge) -> Self {
        let raw = Box::into_raw(Box::new(bridge));
        // SAFETY: `Box::into_raw` never returns null.
        Self(unsafe { NonNull::new_unchecked(raw) })
    }

    pub fn as_conn_ptr(&self) -> *const c_void {
        self.0.as_ptr().cast()
    }

    pub fn set_coalescing(&mut self, value: bool) {
        // SAFETY: `self.0` points to a live `ServerBridge` and no C callback is executing.
        unsafe { (*self.0.as_ptr()).coalescing = value };
    }

    pub fn flush_staged(&mut self) {
        // SAFETY: `self.0` points to a live `ServerBridge` and no C callback is executing.
        unsafe {
            let b = self.0.as_ptr();
            (*b).coalescing = false;
            if !(*b).staged.is_empty() {
                let _ = (*b).tcp.write_all(&(*b).staged);
                (*b).staged.clear();
            }
        }
    }
}

impl Drop for OwnedServerBridge {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from `Box::into_raw` and `ctx` has already been released.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) };
    }
}

/// # Safety
///
/// `raw` must be an inactive `SSLContextRef` and `conn`/`certs` must remain valid for its lifetime.
pub unsafe fn configure_server_ctx(
    raw: *mut c_void,
    conn: *const c_void,
    certs: *const c_void,
    ver: i32,
    request_client_cert: bool,
) -> bool {
    // SAFETY: Caller upholds all pointer and lifecycle preconditions.
    unsafe {
        SSLSetIOFuncs(raw, server_read_cb, server_write_cb) == 0
            && SSLSetConnection(raw, conn) == 0
            && SSLSetCertificate(raw, certs) == 0
            && SSLSetProtocolVersionMin(raw, ver) == 0
            && SSLSetProtocolVersionMax(raw, ver) == 0
            && (!request_client_cert || SSLSetClientSideAuthenticate(raw, K_TRY_AUTHENTICATE) == 0)
    }
}

unsafe extern "C" fn server_read_cb(
    conn: *const c_void,
    data: *mut c_void,
    data_len: *mut usize,
) -> i32 {
    if conn.is_null() || data_len.is_null() {
        return ERR_SEC_IO;
    }
    // SAFETY: Caller passes a valid non-null `data_len` pointer.
    let requested = unsafe { *data_len };
    if requested == 0 {
        return ERR_SEC_SUCCESS;
    }
    if data.is_null() || requested > isize::MAX as usize {
        // SAFETY: `data_len` is valid for writes.
        unsafe { *data_len = 0 };
        return ERR_SEC_IO;
    }
    // SAFETY: Caller passes valid `ServerBridge`, `data` and `data_len` with no outer alias.
    let (filled, status) = unsafe { read_server_raw(conn, data, requested) };
    // SAFETY: `data_len` is valid for writes.
    unsafe { *data_len = filled };
    status
}

/// # Safety
///
/// `conn` must point to a live `ServerBridge` and `data` must point to `len` writable bytes.
unsafe fn read_server_raw(conn: *const c_void, data: *mut c_void, len: usize) -> (usize, i32) {
    let out = data.cast::<u8>();
    // SAFETY: Caller upholds `conn` and `data` validity; zeroing satisfies `&mut [u8]` invariant.
    let (bridge, buf) = unsafe {
        std::ptr::write_bytes(out, 0, len);
        (
            &mut *(conn as *mut ServerBridge),
            std::slice::from_raw_parts_mut(out, len),
        )
    };
    read_server_bytes(bridge, buf)
}

fn read_server_bytes(bridge: &mut ServerBridge, buf: &mut [u8]) -> (usize, i32) {
    let mut filled = 0usize;
    while filled < buf.len() {
        match bridge.tcp.read(&mut buf[filled..]) {
            Ok(0) => return (filled, ERR_SSL_CLOSED_NO_NOTIFY),
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return (filled, ERR_SEC_IO),
        }
    }
    if let Some(cap) = &bridge.capture_inbound {
        if let Ok(mut guard) = cap.lock() {
            if guard.len() < 1024 {
                guard.extend_from_slice(buf);
            }
        }
    }
    (filled, ERR_SEC_SUCCESS)
}

unsafe extern "C" fn server_write_cb(
    conn: *const c_void,
    data: *const c_void,
    data_len: *mut usize,
) -> i32 {
    if conn.is_null() || data_len.is_null() {
        return ERR_SEC_IO;
    }
    // SAFETY: Caller passes a valid non-null `data_len` pointer.
    let requested = unsafe { *data_len };
    if requested == 0 {
        return ERR_SEC_SUCCESS;
    }
    if data.is_null() || requested > isize::MAX as usize {
        // SAFETY: `data_len` is valid for writes.
        unsafe { *data_len = 0 };
        return ERR_SEC_IO;
    }
    // SAFETY: Caller passes valid `ServerBridge`, `data` and `requested` readable bytes.
    let (written, status) = unsafe { write_server_raw(conn, data, requested) };
    // SAFETY: `data_len` is valid for writes.
    unsafe { *data_len = written };
    status
}

/// # Safety
///
/// `conn` must point to a live `ServerBridge` and `data` must point to `len` readable bytes.
unsafe fn write_server_raw(conn: *const c_void, data: *const c_void, len: usize) -> (usize, i32) {
    // SAFETY: Caller upholds `conn` and `data` validity for `len` bytes.
    let (bridge, mut bytes) = unsafe {
        (
            &mut *(conn as *mut ServerBridge),
            std::slice::from_raw_parts(data.cast::<u8>(), len).to_vec(),
        )
    };
    if apply_write_fault(bridge, &mut bytes).is_err() {
        return (0, ERR_SEC_IO);
    }
    write_server_bytes(bridge, &bytes)
}

fn apply_write_fault(bridge: &mut ServerBridge, bytes: &mut [u8]) -> io::Result<()> {
    if matches!(bridge.fault, WireFault::AbortOnChangeCipherSpec) && bytes.first() == Some(&0x14) {
        return Err(io::Error::from(io::ErrorKind::ConnectionAborted));
    }
    if matches!(bridge.fault, WireFault::FlipFirstAppData)
        && !bridge.flipped
        && bytes.first() == Some(&0x17)
        && bytes.len() > 10
    {
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        bridge.flipped = true;
    }
    Ok(())
}

fn write_server_bytes(bridge: &mut ServerBridge, bytes: &[u8]) -> (usize, i32) {
    if bridge.coalescing {
        bridge.staged.extend_from_slice(bytes);
        return (bytes.len(), ERR_SEC_SUCCESS);
    }
    let chunk = match bridge.fault {
        WireFault::ChunkWrites(n) => n.max(1),
        _ => bytes.len().max(1),
    };
    let mut written = 0usize;
    while written < bytes.len() {
        let end = (written + chunk).min(bytes.len());
        match bridge.tcp.write(&bytes[written..end]) {
            Ok(0) => return (written, ERR_SEC_IO),
            Ok(n) => written += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return (written, ERR_SEC_IO),
        }
    }
    (written, ERR_SEC_SUCCESS)
}
