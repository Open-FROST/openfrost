//! This module owns the macOS TLS stream lifetime, session shutdown and write passthrough.

use std::io::{self, Read, Write};

use crate::mac_bridge::{HandshakeDeadline, OwnedBridge};
use crate::mac_cf::CfOwned;
use crate::mac_io::{map_ssl_io_error, ERR_SEC_SUCCESS};
use crate::mac_read::ReadState;
use crate::mac_ssl::{
    commit_tofu, create_client_context, read_negotiated_alpn, resolve_verify_time, run_handshake,
    SSLClose, SSLWrite, ERR_SSL_CLOSED_GRACEFUL,
};
use crate::{PeerCert, ServerName, TlsConfig, TlsError, TofuOutcome};

/// Tracks whether writes are open, shut down via `SSLClose`, or failed on an `SSLWrite` error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteState {
    Open,
    Shutdown,
    Failed,
}

/// macOS `Security.framework` TLS stream owning `SSLContextRef` and a heap-pinned `OwnedBridge`.
pub(crate) struct MacTlsStream<S> {
    // SAFETY: `ctx` stores a raw pointer to `io`'s heap allocation via `SSLSetConnection`. Rust
    // drops struct fields in declaration order, so `ctx` MUST precede `io` to guarantee
    // `CFRelease(ctx)` runs before `OwnedBridge::drop` calls `Box::from_raw`.
    pub(crate) ctx: CfOwned,
    pub(crate) io: OwnedBridge<S>,
    server_name: ServerName,
    peer_cert: PeerCert,
    tofu_outcome: TofuOutcome,
    negotiated_alpn: Option<String>,
    pub(crate) read_state: ReadState,
    pub(crate) write_state: WriteState,
}

// SAFETY: `SSLContextRef` has no thread affinity when exclusively owned (`!Sync`), and every
// inner stream call happens through `&mut self`.
unsafe impl<S: Send> Send for MacTlsStream<S> {}

impl<S> Drop for MacTlsStream<S> {
    fn drop(&mut self) {
        if self.write_state == WriteState::Open && !self.io.is_poisoned() {
            self.write_state = WriteState::Shutdown;
            // SAFETY: `self.ctx` is live, `self.io` outlives `self.ctx`, and callbacks catch
            // panics and never unwind across C frames.
            let _ = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
        }
    }
}

impl<S> MacTlsStream<S> {
    pub(crate) fn server_name(&self) -> &ServerName {
        &self.server_name
    }

    pub(crate) fn peer_cert(&self) -> &PeerCert {
        &self.peer_cert
    }

    pub(crate) fn tofu_outcome(&self) -> TofuOutcome {
        self.tofu_outcome
    }

    pub(crate) fn negotiated_alpn(&self) -> Option<&str> {
        self.negotiated_alpn.as_deref()
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.write_state != WriteState::Open || self.read_state != ReadState::Open
    }

    pub(crate) fn get_ref(&self) -> &S {
        self.io.stream_ref()
    }

    pub(crate) fn get_mut(&mut self) -> &mut S {
        self.io.stream_mut()
    }

    /// Returns the stashed sanitized stream error or maps the SecureTransport status.
    pub(crate) fn finish_io_error(&mut self, status: i32) -> io::Error {
        self.io
            .take_error()
            .unwrap_or_else(|| map_ssl_io_error(status))
    }
}

impl<S: Read + Write> MacTlsStream<S> {
    /// Opens a hardened TLS 1.2 client session over `stream`, verifying trust and pins.
    pub(crate) fn connect(stream: S, config: TlsConfig<'_>) -> Result<Self, TlsError> {
        Self::connect_with_deadline(stream, config, None)
    }

    /// Opens a hardened TLS 1.2 client session with an optional aggregate handshake deadline.
    pub(crate) fn connect_with_deadline(
        stream: S,
        mut config: TlsConfig<'_>,
        deadline: Option<HandshakeDeadline<S>>,
    ) -> Result<Self, TlsError> {
        config.validate()?;
        let now_unix = resolve_verify_time(config.verify_time_unix)?;
        // SAFETY: `io` is declared before `ctx`, so on any early error return Rust drops `ctx`
        // (`CFRelease`) strictly before `OwnedBridge::drop` calls `Box::from_raw`.
        let mut io = OwnedBridge::with_deadline(stream, deadline);
        let ctx = create_client_context(&io, &config)?;
        let verified = run_handshake(&ctx, &mut io, &config, now_unix)?;
        io.clear_handshake_deadline();
        let negotiated_alpn = read_negotiated_alpn(&ctx, &config.alpn)?;
        let tofu_outcome = commit_tofu(verified.tofu_stage, &mut config.trust)?;
        Ok(Self {
            ctx,
            io,
            server_name: config.server_name,
            peer_cert: verified.peer_cert,
            tofu_outcome,
            negotiated_alpn,
            read_state: ReadState::Open,
            write_state: WriteState::Open,
        })
    }

    /// Sends TLS `close_notify`, closes the full SecureTransport session and flushes the stream.
    pub(crate) fn shutdown(&mut self) -> io::Result<()> {
        if self.io.is_poisoned() {
            return Err(io::Error::from(io::ErrorKind::Other));
        }
        match self.write_state {
            WriteState::Shutdown => return Ok(()),
            WriteState::Failed => return Err(io::Error::from(io::ErrorKind::BrokenPipe)),
            WriteState::Open => {}
        }
        self.write_state = WriteState::Shutdown;
        self.io.clear_last_error();
        // SAFETY: `self.ctx` is live, `self.io` outlives `self.ctx`, and no `&mut IoBridge<S>`
        // reference is held across `SSLClose`.
        let status = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
        self.io.rethrow_if_panicked();
        if let Some(err) = self.io.take_error() {
            return Err(err);
        }
        if status == ERR_SEC_SUCCESS || status == ERR_SSL_CLOSED_GRACEFUL {
            return self.io.flush_stream();
        }
        Err(self.finish_io_error(status))
    }

    /// Writes caller plaintext directly into `SSLWrite` with zero Rust plaintext buffering.
    pub(crate) fn write_plaintext(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.write_state != WriteState::Open {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        if self.io.is_poisoned() {
            return Err(io::Error::from(io::ErrorKind::Other));
        }
        self.io.clear_last_error();
        let mut processed = 0usize;
        // SAFETY: `self.ctx` is live, `buf` has `buf.len()` readable bytes, `processed` is valid,
        // and no `&mut IoBridge<S>` reference is held across `SSLWrite`.
        let status = unsafe {
            SSLWrite(
                self.ctx.as_mut_ptr(),
                buf.as_ptr().cast(),
                buf.len(),
                &mut processed,
            )
        };
        self.io.rethrow_if_panicked();
        if status == ERR_SEC_SUCCESS {
            return Ok(processed);
        }
        self.write_state = WriteState::Failed;
        Err(self.finish_io_error(status))
    }

    /// Flushes the underlying transport stream unless a previous write failed or panicked.
    pub(crate) fn flush_transport(&mut self) -> io::Result<()> {
        if self.io.is_poisoned() {
            return Err(io::Error::from(io::ErrorKind::Other));
        }
        if self.write_state == WriteState::Failed {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        self.io.flush_stream()
    }
}
