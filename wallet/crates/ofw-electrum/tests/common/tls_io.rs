//! Raw-pointer SecureTransport read and write callbacks for the loopback test TLS server.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::ptr::{self, NonNull};

pub const ERR_SEC_SUCCESS: i32 = 0;
pub const ERR_SEC_IO: i32 = -36;
pub const ERR_SSL_CLOSED_NO_NOTIFY: i32 = -9816;

struct ServerBridge {
    tcp: TcpStream,
}

/// Raw-pointer owner so `SSL*` callbacks never alias a live `Box`/`&mut` reference.
pub struct OwnedBridge(NonNull<ServerBridge>);

impl OwnedBridge {
    pub fn new(tcp: TcpStream) -> Self {
        let raw = Box::into_raw(Box::new(ServerBridge { tcp }));
        // SAFETY: `Box::into_raw` returns a non-null heap pointer.
        Self(unsafe { NonNull::new_unchecked(raw) })
    }

    pub fn as_conn_ptr(&self) -> *const c_void {
        self.0.as_ptr().cast()
    }
}

impl Drop for OwnedBridge {
    fn drop(&mut self) {
        // SAFETY: Declared after `ctx`, so `ctx` has already closed and released before reclaim.
        let _ = unsafe { Box::from_raw(self.0.as_ptr()) };
    }
}

/// # Safety
///
/// `data_len` must be null or valid for read and write.
unsafe fn validate_cb_args(
    conn: *const c_void,
    data: *const c_void,
    data_len: *mut usize,
) -> Result<usize, i32> {
    if conn.is_null() || data_len.is_null() {
        return Err(ERR_SEC_IO);
    }
    // SAFETY: Caller passes a valid non-null `data_len` pointer.
    let requested = unsafe { *data_len };
    if requested == 0 {
        return Err(ERR_SEC_SUCCESS);
    }
    if data.is_null() || requested > isize::MAX as usize {
        // SAFETY: `data_len` is valid for writes.
        unsafe { *data_len = 0 };
        return Err(ERR_SEC_IO);
    }
    Ok(requested)
}

pub unsafe extern "C" fn server_read_cb(
    conn: *const c_void,
    data: *mut c_void,
    data_len: *mut usize,
) -> i32 {
    // SAFETY: `data_len` is null or valid for read and write.
    let requested = match unsafe { validate_cb_args(conn, data.cast_const(), data_len) } {
        Ok(n) => n,
        Err(status) => return status,
    };
    // SAFETY: Caller passes valid `ServerBridge`, `data` and `requested` writable bytes.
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
    // SAFETY: Caller upholds pointer validity, and zero-init satisfies `&mut [u8]` invariants.
    let (bridge, buf) = unsafe {
        ptr::write_bytes(out, 0, len);
        (
            &mut *(conn as *mut ServerBridge),
            std::slice::from_raw_parts_mut(out, len),
        )
    };
    read_exact_or_status(&mut bridge.tcp, buf)
}

fn read_exact_or_status(tcp: &mut TcpStream, buf: &mut [u8]) -> (usize, i32) {
    let mut filled = 0usize;
    while filled < buf.len() {
        match tcp.read(&mut buf[filled..]) {
            Ok(0) => return (filled, ERR_SSL_CLOSED_NO_NOTIFY),
            Ok(n) => filled += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return (filled, ERR_SEC_IO),
        }
    }
    (filled, ERR_SEC_SUCCESS)
}

pub unsafe extern "C" fn server_write_cb(
    conn: *const c_void,
    data: *const c_void,
    data_len: *mut usize,
) -> i32 {
    // SAFETY: `data_len` is null or valid for read and write.
    let requested = match unsafe { validate_cb_args(conn, data, data_len) } {
        Ok(n) => n,
        Err(status) => return status,
    };
    // SAFETY: Caller passes valid `ServerBridge`, `data` and `requested` readable bytes.
    let (bridge, bytes) = unsafe {
        (
            &mut *(conn as *mut ServerBridge),
            std::slice::from_raw_parts(data.cast::<u8>(), requested),
        )
    };
    let (written, status) = write_exact_or_status(&mut bridge.tcp, bytes);
    // SAFETY: `data_len` is valid for writes.
    unsafe { *data_len = written };
    status
}

fn write_exact_or_status(tcp: &mut TcpStream, bytes: &[u8]) -> (usize, i32) {
    let mut written = 0usize;
    while written < bytes.len() {
        match tcp.write(&bytes[written..]) {
            Ok(0) => return (written, ERR_SEC_IO),
            Ok(n) => written += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return (written, ERR_SEC_IO),
        }
    }
    (written, ERR_SEC_SUCCESS)
}
