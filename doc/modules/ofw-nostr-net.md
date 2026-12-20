# ofw-nostr-net

This crate connects [Nostr sessions](ofw-nostr.md) to relays over TLS and WebSockets.
It uses the wallet's `ofw-tls` and `ofw-ws` clients. The current TLS backend runs on macOS.

## Connections

1. Pass a `wss://` URL to `RelayUrl::parse`. The limit is 2,048 bytes.
   Use an ASCII DNS name, IPv4 address or bracketed IPv6 address.
   The URL may include a nonzero port, path and query. The defaults are 443 and `/`.
   The parser rejects credentials, fragments, malformed percent escapes and raw whitespace.
2. Resolve `server_name()` before starting a read. Pass one IP address to `resolve`.
   The caller owns DNS and its time limit. The endpoint keeps the URL host for TLS and HTTP.
   A literal IP address must match the address the caller supplies.
3. The system roots and host check apply by default. `with_roots` selects a private CA set.
   `with_pin` uses an exact certificate or public key pin and the certificate validity window.
   Use a pin only when the caller knows the correct pin for this endpoint.
4. Call `connect` with an absolute `Instant`. TCP, TLS and the upgrade share at most two seconds.
   A missed deadline gives `Error::Unreachable`. Synchronous system trust calls can return late.
   The driver rejects late results before publishing the connection.

Each `Connection` operation takes one absolute deadline. The transport updates socket
timeouts before each read, write and flush. This covers WebSocket replies to control frames.
The driver also checks buffered TLS reads. Any failed operation ends the connection.
`read` accepts only text and returns the wiping `ofw_nostr::Text` wrapper.
The frame and message limits both use `ofw_nostr::relay::MAX_FRAME` (129 KiB).
The WebSocket client bounds each read to 1,024 frames.
