//! In-memory macOS `kSSLServerSide` loopback TLS server with configurable wire faults.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::ptr;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::cert_gen::{ServerIdentity, TestCf};
use super::server_ffi::{
    configure_server_ctx, OwnedServerBridge, SSLClose, SSLCreateContext, SSLHandshake, SSLRead,
    SSLWrite, ServerBridge, ERR_SEC_SUCCESS, ERR_SSL_CLOSED_GRACEFUL, K_SSL_SERVER_SIDE,
    K_SSL_STREAM_TYPE, K_TLS_PROTOCOL_10, K_TLS_PROTOCOL_12,
};
pub use super::server_ffi::{ServerOpts, WireFault};

/// Active server-side TLS stream passed to test connection handlers.
pub struct ServerTls {
    // SAFETY: `ctx` holds a raw pointer to `io`'s heap allocation and must drop before `io`.
    ctx: TestCf,
    io: OwnedServerBridge,
    closed: bool,
}

impl Drop for ServerTls {
    fn drop(&mut self) {
        if !self.closed {
            // SAFETY: `ctx` is live, `io` outlives `ctx`, and no `&mut ServerBridge` is live.
            let _ = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
        }
    }
}

impl ServerTls {
    /// Starts buffering outgoing ciphertext until [`Self::flush_staged`] sends it in one write.
    pub fn begin_coalesce(&mut self) {
        self.io.set_coalescing(true);
    }

    /// Writes any coalesced ciphertext to the TCP socket in a single call.
    pub fn flush_staged(&mut self) {
        self.io.flush_staged();
    }

    /// Reads up to `buf.len()` decrypted bytes from the client.
    pub fn read_some(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut processed = 0usize;
        // SAFETY: `ctx` is live, `buf` is writable, and no `&mut ServerBridge` is live.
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
            // SAFETY: `ctx` is live, `bytes` is readable, and no `&mut ServerBridge` is live.
            let status = unsafe {
                SSLWrite(
                    self.ctx.as_mut_ptr(),
                    bytes.as_ptr().cast(),
                    bytes.len(),
                    &mut processed,
                )
            };
            if status != ERR_SEC_SUCCESS {
                return Err(io::Error::from(io::ErrorKind::BrokenPipe));
            }
            bytes = &bytes[processed..];
        }
        Ok(())
    }

    /// Sends TLS `close_notify` cleanly and flushes any staged ciphertext.
    pub fn close_notify(&mut self) {
        self.closed = true;
        // SAFETY: `ctx` is live and no `&mut ServerBridge` is live.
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
    spawn_delayed_server(identity, opts, Duration::ZERO, handler)
}

/// Spawns a loopback TLS server that waits `pre_handshake_delay` after accept before TLS starts.
pub fn spawn_delayed_server<F>(
    identity: ServerIdentity,
    opts: ServerOpts,
    pre_handshake_delay: Duration,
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
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
        if !pre_handshake_delay.is_zero() {
            thread::sleep(pre_handshake_delay);
        }
        if let Some(mut tls) = accept_tls(tcp, &identity, &opts) {
            handler(&mut tls);
        }
    });
    (addr, handle)
}

fn accept_tls(tcp: TcpStream, identity: &ServerIdentity, opts: &ServerOpts) -> Option<ServerTls> {
    // SAFETY: `io` precedes `ctx` so on failure `ctx` drops strictly before `Box::from_raw`.
    let io = OwnedServerBridge::new(ServerBridge {
        tcp,
        fault: opts.fault,
        flipped: false,
        coalescing: false,
        staged: Vec::new(),
        capture_inbound: opts.capture_inbound.clone(),
    });
    let ctx = create_server_context(&io, identity, opts)?;
    // SAFETY: `ctx` is live, `io` outlives `ctx`, and no `&mut ServerBridge` is live.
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
    io: &OwnedServerBridge,
    identity: &ServerIdentity,
    opts: &ServerOpts,
) -> Option<TestCf> {
    // SAFETY: `SSLCreateContext` returns a `+1` retained `SSLContextRef` or null.
    let raw = unsafe { SSLCreateContext(ptr::null(), K_SSL_SERVER_SIDE, K_SSL_STREAM_TYPE) };
    // SAFETY: `raw` is null or a `+1` retained `SSLContextRef`.
    let ctx = unsafe { TestCf::from_owned(raw) }?;
    let ver = if opts.tls10_only {
        K_TLS_PROTOCOL_10
    } else {
        K_TLS_PROTOCOL_12
    };
    // SAFETY: `ctx` is inactive and `io` outlives `ctx`.
    let ok = unsafe {
        configure_server_ctx(
            ctx.as_mut_ptr(),
            io.as_conn_ptr(),
            identity.cert_array.as_ptr(),
            ver,
            opts.request_client_cert,
        )
    };
    ok.then_some(ctx)
}
