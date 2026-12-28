# ofw-electrum

`wallet/crates/ofw-electrum` implements the Electrum JSON-RPC client. The client negotiates
protocol versions 1.4 through 1.4.2 with `server.version`.

## Connections

- `transport.rs` opens a TCP connection. For TLS, the client completes the handshake and
  certificate checks through `ofw-tls` before it sends an RPC request.
- `client.rs` sets a deadline for each request and checks the reply ID. `wire.rs` limits the
  length of each line. `subs.rs` tracks subscriptions and queues notifications that arrive
  while the client waits for a reply.

## Merkle proofs

`get_merkle` returns the branch and position that a server claims. `verify_merkle_root` compares
the branch with the root in one 80-byte header. It doesn't know if that header is in a verified
chain. It refuses duplicate subtrees and any tree node that has the shape of a 64-byte
transaction. An honest node fails the second check less than once in a trillion.

The walk itself lives in `ofw-merkle`, which the wallet engine shares. The
[`merkle_root` fuzz target](../../wallet-tools/fuzz/fuzz_targets/merkle_root.rs) covers it. To
confirm a payment in a wallet, use `StoredTx::spv_confirmed` in
[`ofw-wallet`](ofw-wallet.md#proven-confirmations). It checks the header too.

## Deadline tests

On macOS, `tests/tls_deadlines.rs` checks the connect deadline against a peer that stalls the
TLS handshake. Each attempt must return `TimedOut` at or after the deadline. The test checks
the upper time limit only if the peer saw the first byte of a TLS handshake record (`0x16`).
An unexpected byte fails the test. If the peer saw no bytes, the test can retry.

The peer in `tests/common/pin_store.rs` checks for cancellation before each accept attempt.
After it accepts a socket, the peer keeps polling for the first byte even if the sender drops
the completion channel. A read can also end at EOF, on a terminal error or at the read deadline.

`tests/common/stalled_peer_tests.rs` exercises that order without a network connection.
The test drops the sender without a message. The reader returns `WouldBlock` and then `0x7b`.
The peer must report the unexpected byte.
