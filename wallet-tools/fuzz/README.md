# Fuzz

This workspace holds the `cargo-fuzz` targets for OpenFROST Wallet's parsers in `wallet/crates/`.
It is a workspace of its own, separate from the signers' workspace and from `wallet/`, with its own
`Cargo.lock`. A maintainer reviews its lockfile on every change. `wallet/allowed-crates.txt`
doesn't apply to this workspace, because `libfuzzer-sys` and its dependencies never link into the
wallet binary. [doc/design/wallet.md](../../doc/design/wallet.md#dependencies) and decision 25 in
[doc/decisions.md](../../doc/decisions.md#25-the-wallet-has-no-third-party-code-beyond-three-named-exceptions)
give the reasons.

The workspace uses the wallet's vendored copies of `cbc`, `ecdsa`, `signature` and `rfc6979`.

## Setup

Fuzzing needs a nightly Rust toolchain and `cargo-fuzz`.

```sh
rustup toolchain install nightly
cargo install cargo-fuzz --locked
```

## Run

Run these commands from `wallet-tools/fuzz/`. This directory doesn't sit directly inside a parent
Cargo project as `fuzz/`. Pass `--fuzz-dir .` so that `cargo-fuzz` reads this manifest and doesn't
search the repository root.

```sh
cargo +nightly fuzz list --fuzz-dir .
cargo +nightly fuzz run --fuzz-dir . base64_decode -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . hex_decode -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . json_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . http_response -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . ws_frames -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . ws_handshake -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . font_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . ur_decode -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . qr_scan -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . keyring_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . fido_responses -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . descriptor_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . psbt_import -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . raw_tx_verify -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . header_chain_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . merkle_root -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . address_check -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . script_policy -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . amount_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . bip21_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . bip329_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . wallet_card -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . core_rpc_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . storage_plaintext_parse -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . storage_unseal -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . serial_discovery -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . nostr_link -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . nostr_outer -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . nostr_message -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . nostr_relay -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . nostr_url -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . nostr_progress -- -max_total_time=60
```

`cargo-fuzz` writes its build files, corpora and crash artifacts into `target/`, `corpus/` and
`artifacts/`, which `.gitignore` ignores. An empty corpus starts from random bytes. A few sample
HTTP responses in `corpus/http_response/`, each after a byte that chooses the method, help
`http_response` reach header and chunked body parsing quickly.

`seeds/` holds tracked inputs that reach deep paths at once. `seeds/ws_handshake/valid-101` is a
101 reply with `@ACCEPT@` as its `Sec-WebSocket-Accept` value, followed by a few frames.
`seeds/ws_frames/ping-flood` holds 1025 empty pings, which one read would take all at once
without its frame limit. `seeds/ws_frames/binary-65537` holds one binary frame with a 64-bit
length, which the default limits read in two steps. libFuzzer raises its input size limit to fit
the largest input in the corpus, so this seed lets mutated inputs grow to 64 KiB, and runs go more
slowly. `seeds/nostr_outer/signing-creation` selects a signing creation
with no tags, followed by the `ChannelInitData` vector. At startup, the target
checks that both the pinned link and the trusted wallet read this seed as a
signing creation. The `nostr_url` seeds cover a query without a path, an explicit
IPv6 port and a percent escape. The `nostr_progress` seeds split a header over three reads,
combine empty and nonempty records and start a record of maximum length.
Copy a target's seeds into its corpus before a run.

```sh
mkdir -p corpus/ws_handshake corpus/ws_frames corpus/nostr_outer corpus/nostr_url corpus/nostr_progress
cp seeds/nostr_progress/* corpus/nostr_progress/
cp seeds/nostr_url/* corpus/nostr_url/
cp seeds/nostr_outer/* corpus/nostr_outer/
cp seeds/ws_handshake/* corpus/ws_handshake/
cp seeds/ws_frames/* corpus/ws_frames/
```

## Check

The library tests call the same redaction checks as `core_rpc_parse`. They cover addresses that
contain `label:`, `desc:` or the test values for hidden fields.

Run these commands from `wallet-tools/fuzz/` after a change to a target.

```sh
cargo test --locked --lib
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo +nightly fuzz check --fuzz-dir .
```

## Targets

| Target | Crate | Purpose |
| --- | --- | --- |
| [`base64_decode`](fuzz_targets/base64_decode.rs) | `ofw-codec` | The target feeds arbitrary UTF-8 to `base64::decode`. It checks that decoding never panics, checks the output length bound, checks canonical round-trip on accepted text and checks the error order. |
| [`hex_decode`](fuzz_targets/hex_decode.rs) | `ofw-codec` | The target feeds arbitrary UTF-8 to `hex::decode`. It checks that decoding never panics, checks the halved output length, checks case-insensitive round-trip and checks invalid characters before odd length. |
| [`json_parse`](fuzz_targets/json_parse.rs) | `ofw-json` | The target feeds arbitrary bytes to `ofw_json::parse`, once with default limits and once with limits that the first three bytes choose, `max_depth: usize::MAX` included. It checks that parsing never panics and checks every error offset. It checks that an accepted value holds no more values or depth than the limits allow, never deeper than 256 levels, and that `TooDeep` comes at the bracket past the limit. It checks that every accepted value prints no longer than its input and parses back within the same limits. |
| [`http_response`](fuzz_targets/http_response.rs) | `ofw-http` | The target feeds arbitrary bytes as a server response to a `GET` or a `HEAD` through `ofw_http::exchange` with default limits. The first byte chooses the method. It checks that parsing never panics or reads past the given bytes. It checks that every accepted response stays within the limits, and that a response to `HEAD` has no body. |
| [`ws_frames`](fuzz_targets/ws_frames.rs) | `ofw-ws` | The target feeds arbitrary bytes as server frames after a valid handshake through `ofw_ws::WebSocket`, once with default limits and once with small limits that the first five bytes choose. Each run reads messages until an error. It checks that reading never panics, stops reading once its input ends, keeps every message within the limits and never takes more than `max_frames` frames in one read. |
| [`ws_handshake`](fuzz_targets/ws_handshake.rs) | `ofw-ws` | The target feeds arbitrary bytes as the server's reply to `ofw_ws::connect`, with the accept for the client's key in place of each `@ACCEPT@`. It then reads frames until an error or a close. It checks that a handshake succeeds only on a 101 status with the right accept and no extension or subprotocol header, that `connect` never reads past the head's blank line, and that an error quotes at most one line of the head. |
| [`font_parse`](fuzz_targets/font_parse.rs) | `ofw-font` | The target feeds arbitrary bytes to the font parser and exercises glyph lookup, outlines, kerning, drawing and text layout for accepted fonts. |
| [`ur_decode`](fuzz_targets/ur_decode.rs) | `ofw-qr` | The target selects one of two modes from the first byte. Mode 0 splits raw bytes on newlines into `UrDecoder` and checks completed payload bounds. Mode 1 encodes a payload of 1 to 4,096 bytes with a maximum fragment length of 10 to 255 bytes. It drops, repeats, reorders and optionally alters one byte of one part. It can also interleave parts of a second message, so the switch rule runs. It asserts every completed payload matches one of the two inputs. |
| [`qr_scan`](fuzz_targets/qr_scan.rs) | `ofw-qr` | The target selects one of three modes from the first byte. Mode 0 builds grayscale frames up to `MAX_FRAME_SIDE` (4,096) pixels a side. Most raw inputs derive valid strides to reach QR-sized frames and downsampling. One eighth pass raw dimensions and stride so `Frame::new` refusals stay reachable. Mode 0 calls `scan::read` and checks payload count and 1-to-7,089-byte bounds. Mode 1 encodes fuzz bytes as a `QrCode` and renders at scale 2. It checks no read for empty input and an exact round-trip for non-empty input. Mode 2 encodes fuzz bytes, flips up to 64 modules, renders at scale 2 and checks payload count and 1-to-7,089-byte bounds. When zero modules flip, mode 2 checks no read for empty input and an exact round-trip for non-empty input. |
| [`fido_responses`](fuzz_targets/fido_responses.rs) | `ofw-fido` | The first byte selects a reply for `getInfo`, PIN retries, key agreement, a token, an assertion or credential creation. Fixed earlier replies let the target exercise CBOR, COSE keys and authenticator data. |
| [`keyring_parse`](fuzz_targets/keyring_parse.rs) | `ofw-keyslot` | The target feeds arbitrary bytes to `Keyring::parse` for the phone and the desktop. It checks that parsing never panics, that an accepted keyring fits the size cap, and that it serializes back to the same bytes and parses again to the same keyring. |
| [`pending_parse`](fuzz_targets/pending_parse.rs) | `ofw-keyslot` | The target feeds arbitrary bytes to `PendingRecord::parse`, as given and with a corrected digest. It checks that parsing never panics, that an accepted record fits the size and entry caps, and that it serializes back to the same bytes. |
| [`descriptor_parse`](fuzz_targets/descriptor_parse.rs) | `ofw-wallet` | The target feeds arbitrary UTF-8 to `WalletDescriptor::parse` across networks. It checks that parsing never panics, that every accepted descriptor round-trips canonically, and that `Debug` stays redacted. |
| [`psbt_import`](fuzz_targets/psbt_import.rs) | `ofw-psbt` | Feeds arbitrary binary and UTF-8 clipboard data to a BIP-86 wallet. Checks size limits and round trips of accepted packets through both transports. |
| [`raw_tx_verify`](fuzz_targets/raw_tx_verify.rs) | `ofw-wallet` | The target feeds arbitrary bytes to `verify_raw_tx`. It checks that decoding never panics and that accepted transactions obey CVE-2017-12842, base-size, weight and txid bounds. It also checks that each accepted transaction re-encodes to its exact input bytes. |
| [`header_chain_parse`](fuzz_targets/header_chain_parse.rs) | `ofw-wallet` | The target feeds batches of up to 64 arbitrary 80-byte headers to `HeaderChain::apply_headers_at_time` across all five networks. A batch starts at genesis or at a 2016-height checkpoint with ten fuzzed prior timestamps. It checks that PoW, MTP and difficulty checks never panic and keep the tip consistent. A checkpoint takes its hash from the parent field of the first header, so every batch links to the checkpoint and reaches the Median-Time-Past check. A batch starts at a difficulty boundary, so it never reaches a retarget header. |
| [`merkle_root`](fuzz_targets/merkle_root.rs) | `ofw-merkle` | The target feeds arbitrary branches to `merkle_root`. It checks that the walk never panics and that an accepted branch fits its limits and gives the root of a separate walk. It also builds a block of up to 17 transactions and checks that each one proves the root that `bitcoin` computes, unless a node looks like a 64-byte transaction. |
| [`address_check`](fuzz_targets/address_check.rs) | `ofw-wallet` | The target feeds arbitrary UTF-8 to `DerivationState::check_address` for a fixed BIP-86 wallet with a fuzzed extra lookahead. It checks that the check never panics and that an owned answer names an index with the same script. It also checks that the derived address at a fuzzed index checks as owned at that index. |
| [`script_policy`](fuzz_targets/script_policy.rs) | `ofw-script-policy` | Checks arbitrary output, redeem and witness scripts and tapleaves at fixed and arbitrary versions. It compares accepted outputs with `bitcoin` and checks key and signature counts against the template limits. |
| [`amount_parse`](fuzz_targets/amount_parse.rs) | `ofw-wallet` | The target feeds arbitrary UTF-8 to `parse_btc_to_sats` and `parse_sats`, and arbitrary integers to the formatters and fee helpers. It checks that parsing never panics and that every accepted amount stays within `MAX_MONEY` and round-trips through its formatter. It also checks that a fee by weight equals the fee for the BIP-141 virtual size. |
| [`bip21_parse`](fuzz_targets/bip21_parse.rs) | `ofw-wallet` | The target feeds arbitrary UTF-8 to `Bip21Uri::parse` across networks. It checks that parsing never panics and that every accepted payment URI encodes and parses back identically. |
| [`bip329_parse`](fuzz_targets/bip329_parse.rs) | `ofw-wallet` | The target feeds arbitrary UTF-8 JSON Lines to `LabelStore::import_jsonl`. It checks that parsing never panics and that exported JSONL round-trips deterministically. |
| [`wallet_card`](fuzz_targets/wallet_card.rs) | `ofw-wallet` | The target feeds arbitrary UTF-8 to `WalletCard::parse_json` across networks. It checks that parsing never panics and that every accepted card re-encodes and re-parses deterministically. |
| [`core_rpc_parse`](fuzz_targets/core_rpc_parse.rs) | `ofw-core-rpc` | The target feeds wrapped JSON-RPC results and raw HTTP bytes through `CoreRpcClient` under default and tight `RpcLimits`. It exercises `listsinceblock`, `listtransactions`, `gettransaction`, `listdescriptors` and `listunspent`. It checks that parsing never panics and that size caps hold. It also checks category, abandonment and descriptor invariants, and checks that `Debug` output omits labels and descriptors. |
| [`storage_plaintext_parse`](fuzz_targets/storage_plaintext_parse.rs) | `ofw-storage` | The target feeds arbitrary bytes to `fuzz_decode_plaintext`. It checks that parsing never panics and that every accepted `OFWL` v1 log measures and re-encodes to the exact same bytes. |
| [`storage_unseal`](fuzz_targets/storage_unseal.rs) | `ofw-storage` | The target feeds raw bytes, mutated valid `OFWS` v1 envelopes and valid-tag raw plaintexts to `fuzz_unseal_state`. It checks that unsealing never panics and that wrong `state_gen` AAD values always fail. |
| [`serial_discovery`](fuzz_targets/serial_discovery.rs) | `ofw-serial` | Checks macOS callout paths, Linux tty names, sysfs text limits and four-digit USB identifiers without opening ports. |
| [`nostr_link`](fuzz_targets/nostr_link.rs) | `ofw-nostr` | It checks that only one flow accepts a link and that lowercase emission preserves the binding and channel. |
| [`nostr_outer`](fuzz_targets/nostr_outer.rs) | `ofw-nostr` | It tries arbitrary JSON, raw and Base64 NIP-44 payloads, and signed events with arbitrary ciphertext. It checks an authenticated round trip and signs inner drafts with varied scopes, kinds, references and content. It reads signing creations with a pin, a trusted wallet and neither. |
| [`nostr_message`](fuzz_targets/nostr_message.rs) | `ofw-nostr` | It decodes profiles, creation data, lobby messages, DKG payloads, signing tasks and addresses. It checks the consumed prefix byte for byte and rechecks the normalized encoding. A shortened registration must keep its base bytes and at least one valid label. |
| [`nostr_relay`](fuzz_targets/nostr_relay.rs) | `ofw-nostr` | It parses arbitrary frames, signs a test event for verified EVENT round trips and exercises REQ, COUNT and CLOSE with varied ids and filter bounds. |
| [`nostr_url`](fuzz_targets/nostr_url.rs) | `ofw-nostr-net` | It parses complete relay URLs, authorities and paths. It checks the normalized HTTP target, TLS name, port and IP address matching without opening a socket. |
| [`nostr_progress`](fuzz_targets/nostr_progress.rs) | `ofw-nostr-net` | It checks split TLS headers, record lengths and poll boundaries against offsets in the full byte stream. |
