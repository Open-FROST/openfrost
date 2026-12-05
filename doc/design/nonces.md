# Nonces

This note compares ways to top up a signer's nonces for the first goal in
[protocol-goals.md](protocol-goals.md). Under that goal, the user never sees a nonce step, and the
signers can sign a transaction of any size. The note describes the code of Frostsnap's master
branch at `cd9de48`.

## Today

- **Reserves.** The app keeps `N_NONCE_STREAMS = 4` streams per device
  (`frostsnapp/rust/src/coordinator.rs`). A device makes nonces in batches of
  `NONCE_BATCH_SIZE = 30` (`frostsnap_core/src/device.rs`). The app caches the public nonces, and
  the device keeps a seed and an index for each stream.
- **Signing.** A session takes one nonce per input, from one stream per device
  (`NonceCache::new_signing_session`, then `signing_req_sub_segment`). The signers can't sign a
  transaction with more inputs than one stream holds
  ([frostsnap#244](https://github.com/frostsnap/frostsnap/issues/244),
  [frostsnap#526](https://github.com/frostsnap/frostsnap/issues/526)). Upstream PR
  [frostsnap#684](https://github.com/frostsnap/frostsnap/pull/684), which is still open, proposes
  a cap on coin selection at that limit.
- **Top-ups during signing.** A device sends the next batch of that stream's nonces with every set
  of signature shares (`reconcile_coord_nonce_stream_state` in
  `frostsnap_core/src/device_nonces.rs`).
- **Top-ups the user sees.** Wallet creation has a "Preparing devices" step
  (`WalletCreateStep.nonceReplenish`). Wallet recovery shows `NonceReplenishDialog`, and the
  restoration flow calls `replenishNonces`.
- **Top-ups on connect.** The code that asks a device for nonces on connect sits inside a comment
  in `frostsnapp/rust/src/coordinator.rs`.
- **Cost.** A device makes the nonces for an `OpenNonceStreams` request a little at a time
  (`NonceJobBatch::do_work`, one nonce per step). This pacing spreads the work over the time
  between messages. The device makes the batch that it sends with signature shares all at once,
  before it replies. The project has no measurement of the time per nonce on the ESP32-C3.

## Goal

1. **No visible step.** The user sees no nonce step at wallet creation, recovery or restore.
2. **No input limit.** A 200-input consolidation signs like a 2-input payment, with at most a short
   progress indicator.
3. **One design for USB and Nostr.** The design works the same over USB now and over Nostr later
   ([frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)). Over Nostr, signers may not
   be online together, so pre-shared nonces stay valuable.
4. **Safety.** The design keeps the rule from
   [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694), so a signer never issues a
   nonce again and never moves a stream backwards. Old firmware keeps working, within today's
   limits.

## Options

### A. Background top-ups

The app tops up the streams of each idle, connected signer to full. Wallet creation, recovery and
restore no longer wait for nonces, and signing waits only when a stream is empty.

- **For.** A needs no protocol change, because `OpenNonceStreams` and `NonceResponse` are enough.
  Old firmware benefits too.
- **Against.** A removes the visible steps. It doesn't remove the input limit. The device spends
  idle time on nonces, so the app should quietly tell the user that the device is busy.

### B. Larger batches

The device makes larger batches, for example 100 nonces in place of 30, and keeps more per
stream.

- **For.** B changes one constant, and the input limit rises with that constant.
- **Against.** A device already sends a batch with every signature, so B doesn't make top-ups less
  frequent. B raises the limit, but a limit still exists. Each top-up takes longer on the device,
  and the app stores more public nonces. Old firmware stays at 30.

### C. Nonces on demand inside a signing flow

Before a large session, the app finds each device that has no stream with enough nonces. The app
asks that device to extend one stream by exactly the number needed. It waits for the nonces behind
a progress indicator, then signs.

- **For.** C removes the limit. The extra round happens only when a transaction needs it, which
  is rare for small payments.
- **Against.** The device has a fixed batch size, so C needs a new, versioned message that asks
  for *n* more nonces on stream *x*. That is a protocol v2 change, and Frostsnap firmware
  needs an update to use the new message. Over Nostr it adds a round trip for large transactions.

### D. One session over several streams

One signing session draws nonces from more than one stream per device.

- **For.** D raises the limit about fourfold, with no new message for top-ups.
- **Against.** D changes the sign request, which holds one stream's state (`CoordNonceStreamState`)
  per device. The limit stays finite. C covers the same need better.

### E. Large transactions in several sessions

The app signs the inputs in chunks, with top-ups between chunks.

- **Against.** The user would confirm on every device once per chunk. A device that remembered the
  approval across chunks would add security risk. The project rejects E.

## Decision

The original plan took A first, then C, with the cap from frostsnap#684 as a safety net for old
firmware. As of 2026-12-05, OpenFROST no longer plans upstream Frostsnap changes. Background
top-ups belong in OpenFROST Wallet. Shared-core fixes go openly into the pinned fork. Any future
protocol work needs a separate design. OpenFROST makes no change to Signer Protocol v1 or the
Nostr spec.

- **A** removes every visible nonce step with no protocol change, in the app alone. The earlier
  plan proposed A upstream as [frostsnap#701](https://github.com/frostsnap/frostsnap/pull/701).
  That PR tops up nonces in the background. Before a signing session, it prepares any device that
  can't cover the session yet.
- **C** would remove the limit through a future protocol version. It remains a design option with
  no planned upstream implementation.
- **B** can be a small tuning change beside A, if measurements show that the device makes nonces
  fast enough.

While the app prepares a signer, it says "Preparing signature…". It shows no nonce counts, because
the user never needs to learn the term "nonce".

## History

The earlier upstream plan proposed A as
[frostsnap#701](https://github.com/frostsnap/frostsnap/pull/701) and called for a design of C with
Frostsnap's maintainers. OpenFROST no longer plans those upstream follow-ups. The comparison above
remains useful for the OpenFROST Wallet and phone signer work, which must preserve nonce safety
across interrupted or abandoned QR exchanges.
