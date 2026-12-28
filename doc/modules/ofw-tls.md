# ofw-tls

`wallet/crates/ofw-tls` wraps a byte stream in the operating system's TLS and checks the peer's
certificate. It exists because the wallet implements no TLS of its own
([decision 25](../decisions.md)). `ofw-electrum`, `ofw-nostr-net` and `ofw-storage` depend on it.

Only macOS has a backend. It calls `Security.framework` (SecureTransport and `SecTrust`) through
handwritten FFI and needs macOS 12 or later. On every other target, `connect` and `connect_tcp`
return `TlsError::UnsupportedPlatform`. The certificate parser, pins and server names build
everywhere.

## API

| Item | Purpose |
| --- | --- |
| `connect_tcp(addr, timeouts, config)` | It opens a TCP socket and completes the handshake under one deadline. |
| `connect(stream, config)` | It completes the handshake over any `Read + Write` stream. The caller bounds the time. |
| `TlsConfig` | It holds the server name, trust policy, ALPN list and an optional clock for tests. |
| `ServerName` | It holds a canonical lowercase DNS name or an IP address. |
| `TrustPolicy` | It selects how to check the certificate. |
| `CertPin`, `PinKind`, `PinTarget` | They hold a SHA-256 pin, what it covers, and the server and port it belongs to. |
| `PinStore`, `MemoryPinStore` | The trait stores first-use pins. `MemoryPinStore` keeps them in memory, and `ofw-storage` has a saved one. |
| `PeerCert` | It holds the parsed leaf certificate, its digests and its validity window. |
| `TlsStream` | It reads and writes plaintext and reports the certificate, pin result and ALPN choice. |

`TlsStream::get_mut` borrows the transport for timeout changes only. Raw reads or writes through
it break the session. There is no `into_inner`.

## Session rules

- TLS 1.2 is both the lowest and the highest version, so a server that accepts only TLS 1.3 fails
  the handshake.
- The six allowed cipher suites use ECDHE with AES-GCM or ChaCha20-Poly1305.
- Renegotiation, session tickets, false start and a change of server identity are off.
- A server can ask for a client certificate. The client sends none and shows no Keychain prompt.
- SNI carries DNS names only. An IP address goes to the certificate check but not to SNI.
- If the caller offers ALPN names, the server may choose one of them or none. Any other answer
  returns `AlpnMismatch`.

## Trust rules

The leaf certificate must parse, and the clock must be inside its validity window, under every
policy. The parser accepts strict DER only.

| Policy | Also required | Not checked |
| --- | --- | --- |
| `SystemRoots` | `SecTrust` accepts the chain and the server name against the system roots. | |
| `CustomRoots` | The same, against only the given roots. An empty list always fails. | System roots |
| `Pinned` | The leaf matches the exact pin. | Chain and server name |
| `Tofu` | A stored pin matches. Without one, the certificate gets pinned. | Chain and server name |

Trust evaluation never uses the network. The crate turns off certificate fetches and online
revocation checks, so a revoked certificate can pass.

## Pinning

A pin is the SHA-256 digest of the whole leaf certificate (`LeafSha256`) or of its public key
(`SpkiSha256`). A renewed certificate with the same key still matches a public key pin. It fails a
leaf pin.

First use trusts whatever certificate the server shows. An attacker who intercepts that first
connection gets pinned. Compare the digest over another channel if that matters.

- The pin belongs to a server name and port. The target's name must equal the configured name.
- The crate reads the pin during the handshake and records a new one only after the handshake
  completes. An aborted handshake can't fill the store.
- `PinStore::record_first_use` must refuse to replace a pin. A new key returns `PinMismatch` with
  both actual digests. Only the caller can replace a pin, after the user agrees.
- An expired certificate fails even if the pin matches.
- Text from a `PinStore` error appears in `TlsError::PinStore`, so it must hold no secret.

## Deadlines

| Field of `Timeouts` | Default | Bounds |
| --- | --- | --- |
| `connect` | 10 s | TCP connect, handshake, trust check and pin lookup together |
| `read` | 15 s | Each socket read after the handshake |
| `write` | 15 s | Each socket write after the handshake |

`connect_tcp` lowers the socket timeouts to the remaining time before each read or write of the
handshake, so a slow peer can't extend the deadline. It can't stop a trust check or a `PinStore`
call that is running. It checks the deadline again after the trust check and the pin lookup. After
a first-use pin is saved, the call succeeds even if the deadline has passed.

The read and write limits apply to each system call, not to a whole message. A caller that needs one
deadline for a request passes its own stream to `connect`, as `ofw-electrum` does.

## Limits and failures

- A leaf certificate has at most 64 KiB. An ALPN list has at most 8 names of 1 to 255 visible ASCII
  bytes. A DNS name has at most 253 bytes and 63 per label, with no trailing dot or numeric last
  label.
- A read stops with `InvalidData` after 32 empty records in a row.
- A TCP close without `close_notify` returns `UnexpectedEof`, so a cut response never looks
  complete. The read returns the bytes that arrived first.
- A failed write closes the session for reads and writes. If the engine took part of the data, the
  write returns that count, and the next write, flush or shutdown returns the error.
- `shutdown` closes both directions.
- A panic in the caller's stream doesn't cross the C code. It resumes in Rust and closes the
  session.

`TlsError::Io` keeps only the error code or kind. Plaintext goes from the caller's buffer to the
system's engine without another copy in Rust. The system holds the session keys and its own record
buffers, and this crate can't wipe them.

## Tests

All tests run offline. The handshake tests need macOS and use a local server with generated
certificates.

| File | Coverage |
| --- | --- |
| `tests/handshake_roots.rs` | Custom and system roots, wrong names, SNI, an old TLS version and client certificate requests |
| `tests/handshake_tofu.rs` | First use, a changed key, renewal, an aborted handshake and the validity window |
| `tests/connect_deadlines.rs` | One deadline across a slow handshake and a slow pin lookup |
| `tests/framing_limits.rs` | Missing `close_notify`, small chunks, changed ciphertext, panics and read timeouts |
| `tests/write_shutdown.rs`, `tests/hardening_regressions.rs` | Failed and partial writes, shutdown states and restored timeouts |
| `tests/x509_pin.rs`, `tests/x509_hardening.rs` | Certificate parsing, pins, the memory store and ALPN limits |
| `tests/host.rs` | Server names and error text |
| `tests/http_ws.rs` | `ofw-http` credentials and `ofw-ws` messages over TLS |
| `src/mac_tests.rs`, `src/mac_io_tests.rs` | Offline trust settings and the bounds of the C callbacks |
