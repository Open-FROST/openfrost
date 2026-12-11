//! In-memory macOS `kSSLServerSide` loopback TLS server with configurable wire faults.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::cert_gen::{ServerIdentity, TestCf};
use super::server_ffi::{
    configure_server_ctx, SSLClose, SSLCreateContext, SSLHandshake, SSLRead, SSLWrite, ERR_SEC_IO,
    ERR_SEC_SUCCESS, ERR_SSL_CLOSED_GRACEFUL, ERR_SSL_CLOSED_NO_NOTIFY, K_SSL_SERVER_SIDE,
    K_SSL_STREAM_TYPE, K_TLS_PROTOCOL_10, K_TLS_PROTOCOL_12,
};
pub use super::server_ffi::{ServerOpts, WireFault};

struct ServerBridge {
    tcp: TcpStream,
    fault: WireFault,
    flipped: bool,
    coalescing: bool,
    staged: Vec<u8>,
    capture_inbound: Option<Arc<Mutex<Vec<u8>>>>,
}

/// Active server-side TLS stream passed to test connection handlers.
pub struct ServerTls {
    // SAFETY: `ctx` holds a raw pointer to `*io` and must drop before `io`.
    ctx: TestCf,
    io: Box<ServerBridge>,
    closed: bool,
}

impl Drop for ServerTls {
    fn drop(&mut self) {
        if !self.closed {
            // SAFETY: `ctx` and `io` are live during `Drop`.
            let _ = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
        }
    }
}

impl ServerTls {
    /// Starts buffering outgoing ciphertext until [`Self::flush_staged`] sends it in one write.
    pub fn begin_coalesce(&mut self) {
        self.io.coalescing = true;
    }

    /// Writes any coalesced ciphertext to the TCP socket in a single call.
    pub fn flush_staged(&mut self) {
        self.io.coalescing = false;
        if !self.io.staged.is_empty() {
            let _ = self.io.tcp.write_all(&self.io.staged);
            self.io.staged.clear();
        }
    }

    /// Reads up to `buf.len()` decrypted bytes from the client.
    pub fn read_some(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut processed = 0usize;
        // SAFETY: `ctx` is live and `buf` is writable for `buf.len()` bytes.
        let status = unsafe {
            SSLRead(
                self.ctx.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut processed,
            )
        };
        if processed > 0 || status == ERR_SSL_CLOSED_GRACEFUL {
            return Ok(processed);
        }
        Err(io::Error::from(io::ErrorKind::UnexpectedEof))
    }

    /// Writes all plaintext `bytes` to the client.
    pub fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let mut processed = 0usize;
            // SAFETY: `ctx` is live and `bytes` is readable for `bytes.len()` bytes.
            let status = unsafe {
                SSLWrite(
                    self.ctx.as_mut_ptr(),
                    bytes.as_ptr().cast(),
                    bytes.len(),
                    &mut processed,
                )
            };
            if processed == 0 && status != ERR_SEC_SUCCESS {
                return Err(io::Error::from(io::ErrorKind::BrokenPipe));
            }
            bytes = &bytes[processed..];
        }
        Ok(())
    }

    /// Sends TLS `close_notify` cleanly and flushes any staged ciphertext.
    pub fn close_notify(&mut self) {
        self.closed = true;
        // SAFETY: `ctx` and `io` are live.
        let _ = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
        self.flush_staged();
    }

    /// Closes the underlying TCP socket without sending TLS `close_notify`.
    pub fn drop_without_close_notify(&mut self) {
        self.closed = true;
        self.flush_staged();
    }
}

/// Spawns a loopback TLS server handling one connection with `handler`.
pub fn spawn_server<F>(
    identity: ServerIdentity,
    opts: ServerOpts,
    handler: F,
) -> (SocketAddr, JoinHandle<()>)
where
    F: FnOnce(&mut ServerTls) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let handle = thread::spawn(move || {
        let Ok((tcp, _)) = listener.accept() else {
            return;
        };
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
        if let Some(mut tls) = accept_tls(tcp, &identity, &opts) {
            handler(&mut tls);
        }
    });
    (addr, handle)
}

fn accept_tls(tcp: TcpStream, identity: &ServerIdentity, opts: &ServerOpts) -> Option<ServerTls> {
    let mut io = Box::new(ServerBridge {
        tcp,
        fault: opts.fault,
        flipped: false,
        coalescing: false,
        staged: Vec::new(),
        capture_inbound: opts.capture_inbound.clone(),
    });
    let ctx = create_server_context(&mut io, identity, opts)?;
    // SAFETY: `ctx` and `io` are live; `ctx` drops before `io` on failure.
    if unsafe { SSLHandshake(ctx.as_mut_ptr()) } != ERR_SEC_SUCCESS {
        return None;
    }
    let mut tls = ServerTls {
        ctx,
        io,
        closed: false,
    };
    if matches!(opts.fault, WireFault::CoalescePostHandshake) {
        tls.begin_coalesce();
    }
    Some(tls)
}

fn create_server_context(
    io: &mut Box<ServerBridge>,
    identity: &ServerIdentity,
    opts: &ServerOpts,
) -> Option<TestCf> {
    // SAFETY: `SSLCreateContext` returns a `+1` retained `SSLContextRef` or null.
    let raw = unsafe { SSLCreateContext(ptr::null(), K_SSL_SERVER_SIDE, K_SSL_STREAM_TYPE) };
    // SAFETY: `raw` is null or a `+1` retained `SSLContextRef`.
    let ctx = unsafe { TestCf::from_owned(raw) }?;
    let conn: *const c_void = (&mut **io as *mut ServerBridge).cast();
    let ver = if opts.tls10_only {
        K_TLS_PROTOCOL_10
    } else {
        K_TLS_PROTOCOL_12
    };
    let certs = identity.cert_array.as_ptr();
    // SAFETY: `ctx` is inactive and `io` outlives `ctx`.
    let ok = unsafe {
        configure_server_ctx(
            ctx.as_mut_ptr(),
            conn,
            server_read_cb,
            server_write_cb,
            certs,
            ver,
            opts.request_client_cert,
        )
    };
    ok.then_some(ctx)
}

unsafe extern "C" fn server_read_cb(
    conn: *const c_void,
    data: *mut c_void,
    data_len: *mut usize,
) -> i32 {
    // SAFETY: Caller passes valid `ServerBridge`, `data`, and `data_len`.
    let (bridge, buf) = unsafe {
        let b = &mut *(conn as *mut ServerBridge);
        (
            b,
            std::slice::from_raw_parts_mut(data.cast::<u8>(), *data_len),
        )
    };
    let (filled, status) = read_server_bytes(bridge, buf);
    // SAFETY: `data_len` is valid for writes.
    unsafe { *data_len = filled };
    status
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
    // SAFETY: Caller passes valid `ServerBridge`, `data`, and `data_len`.
    let (bridge, mut bytes) = unsafe {
        let b = &mut *(conn as *mut ServerBridge);
        (
            b,
            std::slice::from_raw_parts(data.cast::<u8>(), *data_len).to_vec(),
        )
    };
    if apply_write_fault(bridge, &mut bytes).is_err() || write_server_bytes(bridge, &bytes).is_err()
    {
        // SAFETY: `data_len` is valid for writes.
        unsafe { *data_len = 0 };
        return ERR_SEC_IO;
    }
    ERR_SEC_SUCCESS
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

fn write_server_bytes(bridge: &mut ServerBridge, bytes: &[u8]) -> io::Result<()> {
    if bridge.coalescing {
        bridge.staged.extend_from_slice(bytes);
        return Ok(());
    }
    if let WireFault::ChunkWrites(chunk) = bridge.fault {
        for piece in bytes.chunks(chunk.max(1)) {
            bridge.tcp.write_all(piece)?;
        }
        return Ok(());
    }
    bridge.tcp.write_all(bytes)
}
