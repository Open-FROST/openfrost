//! In-memory macOS `kSSLServerSide` loopback TLS server implementing `Read + Write`.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::ptr;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::cert_gen::{ServerIdentity, TestCf};
use super::tls_io::{server_read_cb, server_write_cb, OwnedBridge, ERR_SEC_SUCCESS};

const K_SSL_SERVER_SIDE: i32 = 0;
const K_SSL_STREAM_TYPE: i32 = 0;
const K_TLS_PROTOCOL_12: i32 = 8;
const ERR_SSL_CLOSED_GRACEFUL: i32 = -9805;

type ReadFn = unsafe extern "C" fn(*const c_void, *mut c_void, *mut usize) -> i32;
type WriteFn = unsafe extern "C" fn(*const c_void, *const c_void, *mut usize) -> i32;

#[link(name = "Security", kind = "framework")]
extern "C" {
    fn SSLCreateContext(alloc: *const c_void, side: i32, conn_type: i32) -> *mut c_void;
    fn SSLSetIOFuncs(ctx: *mut c_void, read_fn: ReadFn, write_fn: WriteFn) -> i32;
    fn SSLSetConnection(ctx: *mut c_void, conn: *const c_void) -> i32;
    fn SSLSetCertificate(ctx: *mut c_void, certs: *const c_void) -> i32;
    fn SSLSetProtocolVersionMin(ctx: *mut c_void, ver: i32) -> i32;
    fn SSLSetProtocolVersionMax(ctx: *mut c_void, ver: i32) -> i32;
    fn SSLHandshake(ctx: *mut c_void) -> i32;
    fn SSLGetBufferedReadSize(ctx: *mut c_void, buf_size: *mut usize) -> i32;
    fn SSLRead(ctx: *mut c_void, data: *mut c_void, len: usize, processed: *mut usize) -> i32;
    fn SSLWrite(ctx: *mut c_void, data: *const c_void, len: usize, processed: *mut usize) -> i32;
    fn SSLClose(ctx: *mut c_void) -> i32;
}

/// Active server-side TLS stream passed to loopback Electrum handlers.
pub struct ServerTls {
    // SAFETY: Field order guarantees `ctx` drops (`SSLClose` + `CFRelease`) strictly before `io`.
    ctx: TestCf,
    _io: OwnedBridge,
}

impl Drop for ServerTls {
    fn drop(&mut self) {
        // SAFETY: `ctx` and `_io` are live until `Drop` completes.
        let _ = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
    }
}

impl ServerTls {
    fn read_buffered_tail(&mut self, tail: &mut [u8]) -> usize {
        if tail.is_empty() {
            return 0;
        }
        let mut buffered = 0usize;
        // SAFETY: `ctx` is live and `buffered` is a valid out-pointer.
        let _ = unsafe { SSLGetBufferedReadSize(self.ctx.as_mut_ptr(), &mut buffered) };
        let extra = buffered.min(tail.len());
        if extra == 0 {
            return 0;
        }
        let mut rest = 0usize;
        // SAFETY: `tail[..extra]` is in bounds and writable.
        let _ = unsafe {
            SSLRead(
                self.ctx.as_mut_ptr(),
                tail.as_mut_ptr().cast(),
                extra,
                &mut rest,
            )
        };
        rest
    }
}

impl Read for ServerTls {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut first = 0usize;
        // SAFETY: `ctx` is live and `buf` has at least one writable byte.
        let status = unsafe {
            SSLRead(
                self.ctx.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                1,
                &mut first,
            )
        };
        if first == 0 {
            if status == ERR_SSL_CLOSED_GRACEFUL {
                return Ok(0);
            }
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        let rest = self.read_buffered_tail(&mut buf[first..]);
        Ok(first + rest)
    }
}

impl Write for ServerTls {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut processed = 0usize;
        // SAFETY: `ctx` is live and `buf` is readable for `buf.len()` bytes.
        let status = unsafe {
            SSLWrite(
                self.ctx.as_mut_ptr(),
                buf.as_ptr().cast(),
                buf.len(),
                &mut processed,
            )
        };
        let accepted = processed.min(buf.len());
        if accepted > 0 || status == ERR_SEC_SUCCESS {
            return Ok(accepted);
        }
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Spawns a loopback TLS server handling `connections` sequential clients with `handler`.
pub fn spawn_tls_server<F>(
    identity: ServerIdentity,
    connections: usize,
    mut handler: F,
) -> (SocketAddr, JoinHandle<()>)
where
    F: FnMut(ServerTls) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let handle = thread::spawn(move || {
        for _ in 0..connections {
            let Ok((tcp, _)) = listener.accept() else {
                break;
            };
            let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
            let _ = tcp.set_write_timeout(Some(Duration::from_secs(15)));
            if let Some(tls) = accept_tls(tcp, &identity) {
                handler(tls);
            }
        }
    });
    (addr, handle)
}

fn accept_tls(tcp: TcpStream, identity: &ServerIdentity) -> Option<ServerTls> {
    let io = OwnedBridge::new(tcp);
    // SAFETY: `SSLCreateContext` returns a `+1` retained `SSLContextRef` or null.
    let raw = unsafe { SSLCreateContext(ptr::null(), K_SSL_SERVER_SIDE, K_SSL_STREAM_TYPE) };
    // SAFETY: `raw` is null or a `+1` retained `SSLContextRef`.
    let ctx = unsafe { TestCf::from_owned(raw) }?;
    if !configure_ctx(
        ctx.as_mut_ptr(),
        io.as_conn_ptr(),
        identity.cert_array.as_ptr(),
    ) {
        return None;
    }
    // SAFETY: `ctx` and `io` stay alive and `ctx` drops strictly before `io` on failure.
    if unsafe { SSLHandshake(ctx.as_mut_ptr()) } != ERR_SEC_SUCCESS {
        return None;
    }
    Some(ServerTls { ctx, _io: io })
}

fn configure_ctx(raw: *mut c_void, conn: *const c_void, certs: *const c_void) -> bool {
    // SAFETY: `raw` is an inactive `SSLContextRef`, and `conn` and `certs` remain valid.
    unsafe {
        SSLSetIOFuncs(raw, server_read_cb, server_write_cb) == 0
            && SSLSetConnection(raw, conn) == 0
            && SSLSetCertificate(raw, certs) == 0
            && SSLSetProtocolVersionMin(raw, K_TLS_PROTOCOL_12) == 0
            && SSLSetProtocolVersionMax(raw, K_TLS_PROTOCOL_12) == 0
    }
}
