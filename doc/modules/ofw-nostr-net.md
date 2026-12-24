# ofw-nostr-net

This crate connects [Nostr sessions](ofw-nostr.md) to relays over TLS and WebSockets.
It uses the wallet's `ofw-tls` and `ofw-ws` clients. The current TLS backend runs on macOS.
Other platforms return `Error::Unsupported` before starting TCP.

## Connections

1. Pass a `wss://` URL to `RelayUrl::parse`. The limit is 2,048 bytes.
   Use an ASCII DNS name, IPv4 address or bracketed IPv6 address.
   The URL may include a nonzero port, path and query. The defaults are 443 and `/`.
   The parser rejects userinfo, fragments, malformed percent escapes and raw whitespace.
   Use only public URLs. Keep tokens and other secrets out of the path and query.
   URL clones share a wiping buffer for the request target. The HTTP upgrade makes an ordinary copy.
2. Resolve `server_name()` before starting a read. Pass one IP address to `resolve`.
   The caller owns DNS and its time limit. The endpoint keeps the URL host for TLS and HTTP.
   A literal IP address must match the address the caller supplies.
3. The system roots and host check apply by default. `with_roots` selects a private CA set.
   `with_pin` uses an exact certificate or public key pin and the certificate validity window.
   Use a pin only when the caller knows the correct pin for this endpoint.
4. Call `connect` with an absolute `Instant`. TCP, TLS and the upgrade share at most two seconds.
   A missed deadline gives `Error::Unreachable`. Synchronous system trust calls can return late.
   The driver rejects late results before publishing the connection.

The [URL fuzz target](../../wallet-tools/fuzz/fuzz_targets/nostr_url.rs) checks that
normalization preserves the host, port, path and TLS name. It also checks literal IP matching.

Each `Connection` operation takes one absolute deadline. The transport updates socket
timeouts before each read, write and flush. This covers WebSocket replies to control frames.
The driver also checks buffered TLS reads. An implicit drop disables TLS writes.
Call `Connection::close` for a normal WebSocket close and a best-effort TLS alert.
They share a 200 ms limit and the caller's earlier deadline.
Any failed operation ends the connection.
A peer close gives `Error::Closed` even if the echo times out.
`read` accepts only text and returns the wiping `ofw_nostr::Text` wrapper.
The frame and message limits both use `ofw_nostr::relay::MAX_FRAME` (129 KiB).
The WebSocket client bounds each message to 1,024 frames, including leading controls.

## One relay

Call `Worker::start` with the endpoint and a fast monotonic clock returning a `Duration`.
Wait for `Update::Connected` with `recv_timeout`. Use the included `Link` for this connection only.
Call `Link::send` with a client message and its absolute reply deadline on that clock.
A request already due at dispatch expires locally. An unsent replacement leaves
the old subscription open. CLOSE has no reply deadline.
A successful enqueue leaves delivery and acceptance open. Use fresh subscription ids.
Read `Reply` and `Expired` updates in order. The worker sends CLOSE for expired subscriptions.
It checks timeouts before accepting a reply and skips late or unrelated replies.
The worker discards a queued CLOSE if the subscription already ended. A CLOSE for an active COUNT remains an error.

Each channel holds 16 items. A full command channel rejects the new request.
If an update cannot fit, the worker finishes the current operation and pauses
new commands and reads. It still checks timers and sends required CLOSE messages.
An ordered queue holds up to 65 extra updates. It has room for every pending
request to expire and one reply or expired unsent command. The worker drains
these updates before taking more work. Timer checks and CLOSE messages pause
while another update waits to enter the full ordered queue. They end when an operation
fails. The worker then only delivers what it holds, so a request that comes due
after the failure gets no expiry update.
Read each expiry by its request ID.
A deadline alone cannot tell you whether an OK is waiting for delivery.

The worker matches a complete frame after retiring due requests and before sending
deferred CLOSE messages. If a CLOSE fails, the worker delivers queued replies
and expiries before reporting the failure or reconnecting. Shutdown can cancel
delivery. A failed mask draw still returns `Error::Entropy` from `stop`.
The session holds at most 64 open subscriptions, count requests and publications in total.
A malformed reply, conflicting request, transport timeout or session overflow ends the connection.
Binary data gives `Error::Binary`. Oversized frames and messages give `Error::TooLarge`.
When an operation fails, the worker reports requests due on the caller clock before
the connection error. It skips this timer pass during shutdown.
Treat outstanding work as unsettled on disconnect.

Between commands the worker checks for ready input without waiting.
When the queue is empty it waits up to 25 ms for input.
A standalone ping or pong also gives the command queue another turn.
The two-second frame deadline starts when the worker begins the poll.
Waiting for the first byte uses part of that budget.
The next session deadline shortens the idle wait. If the wake passes or the
first read times out, the worker checks for ready input without blocking.
After an empty poll reaches its wake, the worker waits up to one millisecond
for a command only if the caller clock and the next deadline are unchanged.
The same rule limits repeated short waits when the update channel is full.
Retiring a deadline gives the next request its own wait.
The poll deadline covers partial TLS records, the rest of the WebSocket
message and any pong replies. A pending request can expire during
a partial read. The worker reports the expiry and continues reading the
same frame. If the frame stalls, the connection timeout follows that update.
A write gets up to two seconds from dispatch, independent of the reply deadline.
A request can expire while its frame is on the way to the relay.
The worker checks for expired requests before and after writing and
between TCP attempts. A timer can wake a blocked write. The worker
reports the expiry and resumes the same write under its original deadline.
During a partial read or blocked write, a coarse clock just short of a request
deadline can still cause repeated short socket waits. These waits end at the
frame deadline. The minimum socket timeout is one microsecond.
It defers any subscription CLOSE until the current frame finishes.
A failed write can still leave a publication unsettled.
Automatic CLOSE messages share one two-second budget across an expiry pass.
Requests that become due while the worker sends those messages join the same pass.
Both the caller's clock and the transport clock limit the batch. A clock advance
can use up the remaining budget between writes or during a retry.
The driver samples the transport clock first. A slow caller clock can only shorten the budget.
A timeout during a partial TLS record or WebSocket frame ends the connection.
Once TLS bytes arrive, empty records cannot restart the idle wait.
If no plaintext arrives by the frame deadline, the worker disconnects.
The [record progress fuzz target](../../wallet-tools/fuzz/fuzz_targets/nostr_progress.rs)
checks the record boundaries across split headers, consecutive records and repeated polls.
A complete message or control frame leaves the connection usable at the deadline.
The worker retires expired requests before it delivers replies.
Call `request_stop` to signal shutdown. `stop` and drop also join the thread.
The worker tries a normal close on a usable socket. It gives the WebSocket close and
TLS alert a fresh 200 ms budget on both clocks. Pending requests cannot shorten
it. The worker abandons an interrupted frame.
Workers check for a stop before starting TCP. A TCP connect or system trust check already in progress can delay the join.

## Several relays

`Pool::start` takes up to 16 endpoints, a shared monotonic clock and a fallible random source.
Use a prompt source such as `ofw_os::random_bytes`. Each call must fill the entire slice.
The pool serializes draws for retry jitter. WebSocket keys and masks use an independent
OS source. Each relay has its own thread, queues and retry timer.
Use `worker(index)` in endpoint order. Poll with `recv_timeout(Duration::ZERO)` when servicing several workers.

A failed attempt or broken connection gives `Update::Retry` with its cause and delay.
The retry window starts at 250 ms and doubles to a maximum of 30 seconds.
Each delay falls in the upper half of its window. A connection lasting 30 seconds resets the window.
The socket failure ends that interval and starts the next availability window.
Time spent delivering a held reply after the failure counts toward the outage.
If that wait reaches the availability deadline, the worker emits `Retry` before
`Unreachable` so the caller can retire the old link first.
A failed key, mask or jitter draw stops the worker with `Error::Entropy` before a retry.
An unsupported platform also stops the worker.
On reconnect, use the new link. Resubmit work explicitly. The pool never replays a publication.

Each worker starts its first connection window when its thread runs.
The pool emits `Update::Unreachable` once after two seconds without a connection, including time between attempts.
Keep calling `history::Read::tick` on the read's own clock. It decides when a connecting peer becomes unreachable.
Call `Read::failed` for a lost connection during a pending query. Later retries cannot complete that query.
Only apply `Read::connected` to a peer still connecting for that read.
The pool does not advance history or change a relay's access refusal rules.

`Pool::stop` signals all workers before joining them. Shutdown interrupts retry waits.
