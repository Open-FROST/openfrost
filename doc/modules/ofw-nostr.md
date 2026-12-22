# ofw-nostr

[`ofw-nostr`](../../wallet/crates/ofw-nostr/) reads and writes the
[Nostr Coordination Protocol, Draft 0.1](../protocol/nostr-coordination.md).
Stage 1 covers the wire format. Stage 2a adds relay sessions, history reads
and sends. All of these run in memory. The caller supplies the connections,
database, monotonic time and deadlines.

## Keys and dependencies

The [wallet design](../design/wallet.md#modules) names `schnorr_fun` for NIP-01.
The wallet hasn't vendored that crate. The wallet uses libsecp256k1's BIP-340
signatures and ECDH through `secp256k1`, under the same
[crypto exception](../design/wallet.md#dependencies). RustCrypto supplies
SHA-256, HMAC, HKDF and ChaCha20. The wallet uses [`ofw-codec`](ofw-codec.md)
for strict hex and Base64 and `ofw-json` for parsing and canonical JSON.

Pass a fallible CSPRNG such as `ofw_os::random_bytes` to signing and sealing. It must
fill the whole slice on success. An entropy failure stops the operation.

## Secrets in memory

Keep links, access structure ids, root keys, sign tasks and decrypted events
out of logs. `ofw_secret::Secret` wipes its entire fixed heap allocation on
drop. `Temporary` guards stack arrays and the original heap buffer in
`Text::from(String)`. Both use volatile writes on normal return, errors
and panic unwinding.

| Secret | Storage and lifetime |
| --- | --- |
| Nostr identity key | `Identity` owns a 32-byte `Secret` for its lifetime. A throwaway identity lasts for one signature. Signing also holds 32 auxiliary random bytes in a `Secret` for that call. |
| Channel secret | `ChannelSecret` owns a 16-byte `Secret`, including inside a `Link`. Signing derivation guards the full 32-byte digest with `Temporary` until it copies the first half. |
| Invitation | `Link::encode` returns the secret link text in a `Secret`. `parse_secret` drops its input on every exit. An opened invite holds its plaintext in a `Secret` until it derives the subchannel. |
| Channel shared secret | `Temporary` guards the 32-byte hash during derivation. The channel uses a copy directly as its NIP-44 conversation key. A `ConversationKey` owns that `Secret` until the channel drops. |
| Invite conversation key | ECDH and HKDF produce a 64-byte point and a 32-byte extracted key. Separate `Temporary` guards wipe both when `ecdh` exits. The returned `ConversationKey` holds a `Secret` for the invite operation or until its caller drops the key. |
| Root polynomial | The coefficients grant access to the channel. `RootPolynomial` holds them in a `Secret` until the creation drops, including on a later decode failure. |
| Recovery share image | `SharePoint` owns a 33-byte `Secret` until the share image drops. |
| Master application key | `MasterAppKey` owns a 65-byte `Secret` for the point and chain code in each local transaction input or output. Dropping the owner wipes the copy. |
| Access structure id | `Temporary` guards the 32-byte digest until `access_structure_id` returns a copy in a `Secret`. The signing derivation, wallet check or external caller drops that copy. `Wallet` keeps only a comparison hash for its lifetime. |
| Coordinator randomness | A signing request owns 32 bytes in a `Randomness` backed by a `Secret`. That copy lasts until the request drops. Encodings and decrypted events have separate copies. |
| NIP-44 message keys | Each encryption or decryption expands one 76-byte `Secret` for the call. It holds a 32-byte ChaCha20 key, a 12-byte nonce and a 32-byte HMAC key. ChaCha20 wipes its state and stream buffer on drop. |

### Plaintext copies

At threshold one, the recovery share image gives the entire root polynomial.
The master application point gives the entire application polynomial. Either
point lets its holder derive the access structure id and signing channel
secret. During access id derivation, `Temporary` wipes the serialized
application point after the hash borrows its bytes.
The decoder copies these fields directly into wiping storage, even
when a later field fails. Use `from_bytes` to import either field and
`as_bytes` to borrow its contents.

`Wire::encode` returns binary `Encoded` data. `Wire::content`, `Draft::content`
and `Event::json` use `Text`. Both wrappers own a `Secret`, redact debug
output and omit ordinary equality outside unit tests. Outgoing EVENT frames render directly
into a fixed wiping buffer. The parser streams event content into wiping
storage. [`ofw-json`](ofw-json.md) wipes the
scratch bytes for each decoded escape. Hashing and serialization borrow fields.
The Base64 decoder checks the entire text before writing message bytes
directly into a `Secret`. Even padded endings need no temporary arrays.
Each temporary encoding lasts for its operation. Each returned buffer
lasts until the caller drops the buffer or its enclosing event.
Converting an owned `String` to `Text` wipes the full source allocation,
including spare capacity that can hold truncated text.

NIP-44 keeps the padded plaintext in a `Secret` for one call. Decryption
returns a separate unpadded `Secret`. Channel decryption drops that copy
after it parses the inner event. A direct caller owns the returned copy.

### Limits

- The vendored HKDF, HMAC and SHA-256 implementations can retain keyed
  bytes after drop. Their APIs give no way to wipe the internal states,
  hash buffers or intermediate HKDF output blocks.
- Drop guards borrow the temporary secp256k1 keypairs and the ECDH secret
  scalar. They call `non_secure_erase` after use and during unwinding. This
  cannot cover library internals, register copies or stack moves. A process
  abort skips drop guards.
- The application tweak calculation wipes its HMAC-SHA-512 output and
  left half. Public point and scalar temporaries and the wallet comparison
  hash have no wipe guarantee.
- Callers must wipe borrowed inputs and any copies they make. Ordinary
  decoded fields such as profile names, memos and transaction data can
  remain in memory.

## Use

1. Pass an owned `Secret` to `Link::parse_secret` to wipe it on every exit.
   `Link::parse` and `Link::parse_for` borrow UTF-8 from the caller. Borrow it
   from a `Secret` and wipe the source after use. Use `Link::channel`
   to keep the host or creation pin. A local wallet starts with
   `ChannelSecret::signing` and `Scope::Signing(None)`.
2. Construct an `Inner` and pass it to `Channel::sign_inner`. References are
   inner ids. Use `Author::Throwaway` for signing-channel creation. Only a
   generated identity can send a profile. `Channel::seal` wraps the signed
   event under a fresh outer key. Pass the current Unix time in seconds.
3. Use `Channel::receive` to verify both events, decrypt, check the channel
   and interpret the message. For an existing wallet, supply `Wallet::new`
   with its trusted access structure id, purpose and owner expectations.
   Creators use `Owners::Exact` to check every share index and its owner.
   Other members use `Owners::Known` to check their saved assignments.
   Coordinators without shares do not affect either comparison. Repeated
   keys or share indices invalidate the list.
   Without a wallet, signing-channel creation requires a matching pin.
4. A relay reader can parse an `Event`, check `Channel::expiration`, then call
   `Channel::decrypt` and `Channel::read_inner`. Expiration is advisory. A
   relay can sign a new envelope around the same ciphertext. Deduplicate on
   the returned inner id and retain the first accepted creation during replay.

### Receive outcomes for replay

- Skip `Error::Ignored` for unrelated kinds and rejected creations. A verified
  signing creation with unreadable content or a failed pin or wallet check
  also gives this outcome. Supplying neither wallet nor pin for a signing
  creation is a caller error (`Error::Event`).
- A malformed peer message gives an error and cannot cancel recovery.
- `KeygenCreation(None)` still establishes a lobby. Only a verified leader's
  `RecoveryCreation(None)` signals cancellation for unreadable metadata.
- `InvalidStart` retains the verified event with its id, author and time. Check
  the host and creation time, then count distinct host start ids for equivocation
  before rejecting the bad references. Never open an invite from that event.
  Neither unreadable metadata nor an invalid start can be sent.
- Profile fields accept JSON null as absent. In a channel, the verified author
  supplies the identity even if the metadata carries a conflicting public key.
  Senders omit the public key.

A successful wire decode does not authorize a signer, transaction or task.

## Relay sessions

Keep one `Session` per connection. Give `send` a `Client` message and an
absolute deadline on the caller's monotonic clock. Send the returned text
as one frame. Call `tick` before delivering frames at the same instant.
Forward each timeout to the matching read or publication. Send the CLOSE
frame that comes with a subscription timeout.

For a worker queue, use `Prepared::new` to own the frame and its correlation key.
Pass it to `Session::send_prepared` with a limit on pending work.
Live subscriptions count toward the limit. Replacements and closes still work at capacity.
Conflicts give `Unexpected` even at capacity. Only a new valid request can give `Limit` here.
If a request expired in the queue, use `unsent_timeout` to report it
without sending the request or its CLOSE. An unsent replacement leaves
the previous subscription open. Use fresh ids to avoid this ambiguity.
Skip a queued CLOSE when `redundant_close` returns true. A timeout or CLOSED can retire a subscription while CLOSE waits.
Use `next_deadline` to bound the wait for a reply.
The [relay driver](ofw-nostr-net.md) handles these steps.

`receive` accepts one relay frame. It verifies event signatures and checks
the request id. EOSE ends the wait for stored events. The subscription
stays open for live events until CLOSE or CLOSED. A new REQ under the same
id replaces the subscription. Use fresh ids to distinguish late replies.
The session passes through NOTICE and AUTH. Treat all relay text as
untrusted. The session never authenticates on its own.
An accepting OK may carry an empty string or free text. A rejecting
OK or CLOSED must include a reason prefix ending in a colon.

The frame limit allows 128 KiB for the event and 1 KiB for framing.
Control replies have a separate 4 KiB limit, seven JSON values and two
container levels. EOSE allows up to 16 additional NIP-67 hint strings.
The reader ignores unknown hints, follows `more` and treats `auth` or
conflicting hints as an unchecked read. A `finish` hint leaves all page
and boundary checks in place. Subscription ids have 1 to 64 Unicode characters.
The driver must enforce the frame size before buffering the text.

## History and replay

Process local history oldest first. Then call `Replay::after_local` with
the channel. Batches and lobby send decisions must match its id and scope.
Open the live subscription with `Replay::live` on each available connection
before its first history request. Signal `live_opened` and process live
events as they arrive. A creator missing a local creation searches before
processing other messages.

1. When `Replay::start` returns true, start a `Read` with a fresh round
   number. Give `start` and `Read::new` the same strictly increasing round
   number for each attempt, including creation lookups. Stale completions
   cannot advance either schedule. Pass the same relay numbers throughout that read. Call
   `connected` on connection and `tick` for the two-second connect deadline.
2. Send `Read::request` once on connection and after each EOSE or COUNT
   if the relay still has work. Use the session to close each page at
   EOSE or on early termination. Pass correlated replies to `Read::receive`
   with a hook such as `|e| channel.decrypt(e).is_ok()`. The hook can check
   advisory expiration too. Report a timeout with `timeout` and a transport
   or frame failure with `failed`.
3. Once all relays have stopped, call `finish`. Process `Batch::events`
   in order, even on incomplete reads. These are signed outer JSON texts
   in wiping storage. Each accepted outer id appears once per read.
   Earlier seconds come first, then higher outer ids within a second.
   Deduplicate inner ids across rewrappings, local data, live events and
   repeated reads in the application.
4. Call `Replay::processed` after each batch. An incomplete read schedules
   another after 1, 2 and 4 seconds in turn. The fourth batch opens the
   replay gate even if the read is incomplete. Lobby messages and held Finish
   lookups wait for this gate.

If a batch is lost, call `Replay::lost` or `Lookup::lost` with the active
round and current time. It counts as one incomplete attempt. A duplicate
report or a late batch cannot change the schedule. Pass any available
partial batch through the normal path to keep its events.

Each relay starts with 500 events, newest first. A short page can reflect
a relay's own cap. The cursor includes the oldest second again and tracks
every distinct matching id in it, including undecryptable events. If the
page stays in that second, the reader doubles the limit up to 10,001.
Reaching an earlier second closes the boundary. A short larger probe
must repeat every known id once and add none. It must return fewer than
500 events and fewer than the largest distinct page with an `until` filter.
The first page has no time filter and may have a higher cap.

For a lone event the reader can ask for two and check for the same id.
If only the first page held more than one event, this probe still needs
an exact COUNT. After either accepted short result the reader checks
that older history is empty. An older event contradicts the probe and
leaves the read incomplete. Ambiguous ties need an exact COUNT for that
second. A relay that always returns just one event and hides all older
history is indistinguishable from one with only that event.

The batch holds up to 10,000 distinct accepted envelopes and 32 MiB of
canonical event JSON across all relays. The reader also bounds each relay
to 200 pages, 10,000 tracked ids per boundary and the requested event count
per page. A separate 256 MiB scan limit per relay counts canonical JSON
even for repeated or undecryptable envelopes. Exceeding a bound, a
timeout, a failed relay, an unchecked second, an increase in page
timestamps or an event outside the filter leaves the read incomplete.
A full read needs at least one full relay. The only other allowed outcomes
are a missed connection deadline or an initial CLOSED with an
`auth-required:`, `restricted:` or `blocked:` prefix before any events.
A later CLOSED fails the read. A refused COUNT leaves a second unchecked.

## Creation and publication

Give `Lookup::observe` local and live envelopes. Signing creators supply
a wallet with exact assignments. When `start` succeeds, run a read and
pass the batch to `finish`. Even the event that contradicts a short probe
can contain a valid creation. The lookup keeps the earliest verified
candidate in replay order across attempts. It retries incomplete reads
after 2, 4, 8, 16 and 32 seconds. A complete read or the sixth attempt
selects the candidate. Only a search with no candidate allows publication.
A local or live creation settles the search immediately and preserves
any candidate already found.

Pass a locally sealed event to `Publication::new`. It checks the inner
payload and rejects receive-only outcomes. A creation requires
the matching lookup's publish decision. A live creation still wins before
this call, even during a read. Finish that outstanding read once. A successful
publication constructor consumes the decision. A generated identity can
send a lobby profile with the matching `Replay::after_local`. Skip it
if local history already holds the same profile from that author.
Keygen and recovery lobby messages still require completed relay replay.
Take every `next_request` and send it through the corresponding session.
Report a lost connection with `failed` even if the request is still queued.
Forward OK and timeout only for dispatched requests.
Drain `take_effect` at construction and after each change.

- Show chat and shared addresses as pending immediately. Record the
  inner id on first acceptance.
- Apply other messages locally on first acceptance.
- Purge the outer id from storage if no relay accepts, including an
  empty relay set. The publication never retries.

## Bounds and compatibility

- Event JSON has a local limit of 128 KiB, 32,768 values and three container
  levels. The parser requires the seven NIP-01 fields. The outer event needs
  at least one matching `h` tag. Unknown tags and extra elements are ignored.
  Expiration never blocks decryption. The advisory helper uses the first
  `expiration` value made of ASCII digits that fits in a `u64`. It skips
  malformed values and ignores later tags. The `nostr` 0.44.8 reader tries
  only the first tag with that name, requires exactly two elements and
  accepts a leading plus sign.
- Channel sends allow 1 through 65,408 plaintext bytes. Receivers allow the
  full two-byte NIP-44 length through 65,535. They recognize a leading `#`
  as an unsupported version and check the 132 to 87,472 byte Base64 range
  before decoding, then the 99 to 65,603 raw bytes, version, MAC,
  padding and UTF-8. A channel uses the shared secret directly. An invite uses
  the ECDH conversation key and raw binary plaintext.
- `Wire` implements bincode 2 standard encoding by hand. It caps depth at 24
  and charges encoded bytes and collection elements against a 1 MiB budget.
  It checks counts before allocation and rejects zero-length byte arrays.
  A root polynomial needs a nonzero constant and valid points. Later
  coefficients may be zero. Standalone signer labels must meet the same
  field limits as announcements. The reader checks both borrowed fields
  before allocating strings. `decode` reports bytes consumed.
  Readers ignore later fields, except the two optional signer extensions.
  Only a top-level message can carry labels. A discarded extension changes
  neither the consumed length nor the budget. Valid hardware labels survive
  an invalid neighbor. App keys never receive manufacturer labels.
- The wallet rejects overlong varints, including after zigzag encoding.
  Each keygen proof of possession needs a valid x-only nonce and a
  response below the curve order. The response may be zero. Stage 2
  must verify the proof against its message and key.
  `UnsignedEvent` needs a 64-character lowercase hex id, an x-only curve point
  and 32 hash bytes. The reader checks each length prefix before it
  reads the corresponding field. Stage 2 must recompute the event hash and
  authorize the key.
- The [wire vectors](../protocol/vectors/README.md) use some synthetic ids.
  Like Frostsnap, the roster reader treats a coordinator key as 32 opaque
  bytes. It rejects duplicate keys and duplicate share indices, including
  repeats within a single `ParticipantShares`. Signing keys and link hosts must
  parse as curve points. Stage 2 must validate registration ids, membership,
  invite selection, proof validity, tasks and wallet ownership before use.
- The receiver checks version 2, zero padding and normal address indices
  below 2³¹. Chat replies use only the first `e` tag and require its id
  to use lowercase hex. See the
  [compatibility notes](../protocol/nostr-coordination.md#12-compatibility)
  for the differences from Frostsnap at `6d2173fd`.

## Coverage by section

| Section | Status | Scope |
| --- | --- | --- |
| 1. Overview | Covered | The four channel scopes select keys, lifetimes and inner kinds. |
| 2. Channels | Covered | Random and derived secrets, host binding, application polynomial and access structure id. |
| 3. Links | Covered | Exact prefixes, validated hosts, creation pins and lower-case emission. |
| 4. Transport | Covered | Filters, signed envelopes, expiration, NIP-44 v2 and relay frames. [The network driver](ofw-nostr-net.md) handles WSS connections. |
| 5. Inner events | Covered | Verification, dispatch, tags, payloads, extensions, profiles and creation checks. The caller applies replay and publication effects. |
| 6. Keygen | Stage 2 | The wire types and encrypted invites are covered. Lobby selection, devices and DKG rounds remain. |
| 7. Signing | Stage 2 | The wire types, creation checks, chat and addresses are covered. Task authorization, nonce storage, blinding, session ids and signing rounds remain. |
| 8. Recovery | Stage 2 | Metadata, posts and references are covered. The pool, search and newest Finish rule remain. |
| 9. Other manufacturers | Covered | Optional labels on Register and Share. The signer announcement supplies the fields in stage 2. |
| 10. History | Stage 2b | Sessions, timed page caps, outer deduplication, replay and lookup retries after lost batches, creation candidates and send outcomes. The driver handles relay I/O. Storage and live delivery to the wallet remain. |
| 11. Security | Stage 2 | Input bounds, signature checks and secret redaction are covered. Sealed storage, signer checks and protocol guarantees remain. |
| 12. Compatibility | Stage 2 | The draft's stricter checks are covered. Live Frostsnap interoperability remains. |
| 13. Open questions | Not planned | No speculative wire changes. Secret redaction and the receiver checks apply now. |
| 14. Vectors | Covered | All channel, link, message and profile cases. |

## Tests

The crate reads the repository vectors in place. It compares decoded fields,
bytes consumed, re-encoded bytes and Base64. The public NIP-44 v2 fixture is
[`nip44.vectors.json`](../../wallet/crates/ofw-nostr/tests/nip44.vectors.json),
SHA-256 `269ed0f69e4c192512cc779e78c555090cebc7c785b609e338a62afc3ce25040`.
Local tests cover tampering, entropy failures, sizes, owner checks, signer
extensions, the derived channel for the published polynomial, wiping during
unwind and decode failures, and the Bitcoin and Nostr task layouts that lack upstream vectors.
Scripted relay tests cover frame limits, correlation, timeouts, cursor
boundaries, read budgets, replay, creation searches and send outcomes.
The [fuzz workspace](../../wallet-tools/fuzz/README.md#targets) has
`nostr_link`, `nostr_outer`, `nostr_message` and `nostr_relay`. The relay
target also signs test events to reach verified replies and varies ids
and filters across outgoing requests.
