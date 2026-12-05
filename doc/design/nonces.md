# Nonces

This note compares ways to top up a signer's nonces so that the user never sees a nonce step and a
transaction of any size can be signed. It is the first goal in
[protocol-goals.md](protocol-goals.md). The code it describes is Frostsnap's master branch at
`cd9de48`.

## Today

- **Reserves.** The app keeps `N_NONCE_STREAMS = 4` streams per device
  (`frostsnapp/rust/src/coordinator.rs`). A device makes nonces in batches of
  `NONCE_BATCH_SIZE = 30` (`frostsnap_core/src/device.rs`). The app caches the public nonces, and
  the device keeps a seed and an index for each stream.
- **Signing.** A session takes one nonce per input, from one stream per device
  (`NonceCache::new_signing_session`, then `signing_req_sub_segment`). A transaction with more
  inputs than one stream holds can't be signed
  ([frostsnap#244](https://github.com/frostsnap/frostsnap/issues/244),
  [frostsnap#526](https://github.com/frostsnap/frostsnap/issues/526)). Upstream PR
  [frostsnap#684](https://github.com/frostsnap/frostsnap/pull/684), which is still open, proposes
  a cap on coin selection at that limit.
- **Top-ups while signing.** A device sends the next batch of that stream's nonces with every set
  of signature shares (`reconcile_coord_nonce_stream_state` in
  `frostsnap_core/src/device_nonces.rs`).
- **Top-ups the user sees.** Wallet creation has a "Preparing devices" step
  (`WalletCreateStep.nonceReplenish`). Recovering a wallet shows `NonceReplenishDialog`, and the
  restoration flow calls `replenishNonces`.
- **Top-ups on connect.** The code that asks a device for nonces when it connects is commented
  out in `frostsnapp/rust/src/coordinator.rs`.
- **Cost.** A device makes the nonces that `OpenNonceStreams` asks for a little at a time
  (`NonceJobBatch::do_work`, one nonce per step), so that work is spread out between messages. It
  makes the batch it sends with signature shares in one go, before it replies. The time per nonce
  on the ESP32-C3 hasn't been measured.

## Goal

The goal has four parts.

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

Whenever a signer is connected and idle, the app tops up its streams to full. Wallet creation,
recovery and restore stop waiting for nonces, and signing waits only if a stream is truly empty.

- **For.** A needs no protocol change, because `OpenNonceStreams` and `NonceResponse` are enough.
  Old firmware benefits too.
- **Against.** A removes the visible steps but not the input limit. The device spends idle time
  making nonces, so the app should tell the user quietly that it is busy.

### B. Larger batches

The device makes larger batches, for example 100 nonces in place of 30, and keeps more per
stream.

- **For.** B changes one constant, and the input limit rises with that constant.
- **Against.** A device already sends a batch with every signature, so B doesn't make top-ups less
  frequent. The limit is higher but remains. Each refill takes longer on the device, and the
  app stores more public nonces. Old firmware stays at 30.

### C. Nonces on demand inside a signing flow

Before a large session, if no stream of a device holds enough nonces, the app asks that device to
extend one stream by exactly the number needed. It waits for them behind a progress indicator,
then signs.

- **For.** C removes the limit. The extra round happens only when a transaction needs it, which
  is rare for small payments.
- **Against.** The batch size is fixed on the device today, so C needs a new, versioned message
  that asks for *n* more nonces on stream *x*. That is a protocol v2 change, and Frostsnap firmware
  needs an update to use the new message. Over Nostr it adds a round trip for large transactions.

### D. One session over several streams

One signing session draws nonces from more than one stream per device.

- **For.** D raises the limit about fourfold, with no new message for refills.
- **Against.** D changes the sign request, which holds one stream's state (`CoordNonceStreamState`)
  per device today, and the limit is still finite. C covers the same need better.

### E. Large transactions in several sessions

The app signs the inputs in chunks, with refills between chunks.

- **Against.** The user would confirm on every device once per chunk. A device that remembered the
  approval across chunks would add security risk. The project rejects E.

## Decision

The original plan took A first, then C, with the cap from frostsnap#684 as a safety net for old
firmware. As of 2026-12-05, OpenFROST no longer plans upstream Frostsnap changes. Background
top-ups belong in OpenFROST Wallet. Shared-core fixes go openly into the pinned fork. Any future
protocol work needs a separate design, and Signer Protocol v1 and the Nostr spec stay unchanged.

- **A** removes every visible nonce step with no protocol change, in the app alone. It was proposed
  upstream as [frostsnap#701](https://github.com/frostsnap/frostsnap/pull/701), which tops up
  nonces in the background and, before signing, prepares any device that can't cover the session
  yet.
- **C** would remove the limit through a future protocol version. It remains a design option,
  without a planned upstream implementation.
- **B** can be a small tuning change beside A, if measurements show that the device makes nonces
  fast enough.

While the app prepares a signer, it says "Preparing signature…" and shows no nonce counts, because
nonces are a term the user never needs to learn.

## History

The earlier upstream plan proposed A as
[frostsnap#701](https://github.com/frostsnap/frostsnap/pull/701) and called for designing C with
Frostsnap's maintainers. Those upstream follow-ups are no longer planned. The comparison above
remains useful for the wallet and phone signer work, which must preserve nonce safety across
interrupted or abandoned QR exchanges.
