# Fuzz

This workspace holds the `cargo-fuzz` targets for OpenFROST Wallet's parsers in `wallet/crates/`.
It is a workspace of its own, separate from the signers' workspace and from `wallet/`, with its own
`Cargo.lock`. A maintainer reviews its lockfile on every change. `wallet/allowed-crates.txt`
doesn't apply to this workspace, because `libfuzzer-sys` and its dependencies never link into the
wallet binary. [doc/design/wallet.md](../../doc/design/wallet.md#dependencies) and decision 25 in
[doc/decisions.md](../../doc/decisions.md#25-the-wallet-has-no-third-party-code-beyond-three-named-exceptions)
give the reasons.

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
cargo +nightly fuzz run --fuzz-dir . font_parse -- -max_total_time=60
```

`cargo-fuzz` writes its build files, corpora and crash artifacts into `target/`, `corpus/` and
`artifacts/`, which `.gitignore` ignores. An empty corpus starts from random bytes. A few sample
HTTP responses in `corpus/http_response/` help `http_response` reach header and chunked body
parsing quickly.

## Check

Run these commands from `wallet-tools/fuzz/` after a change to a target.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo +nightly fuzz check --fuzz-dir .
```

## Targets

| Target | Crate | Purpose |
| --- | --- | --- |
| [`base64_decode`](fuzz_targets/base64_decode.rs) | `ofw-codec` | The target feeds arbitrary UTF-8 to `base64::decode`. It checks that decoding never panics, checks the output length bound, checks canonical round-trip on accepted text and checks the error order. |
| [`hex_decode`](fuzz_targets/hex_decode.rs) | `ofw-codec` | The target feeds arbitrary UTF-8 to `hex::decode`. It checks that decoding never panics, checks the halved output length, checks case-insensitive round-trip and checks invalid characters before odd length. |
| [`json_parse`](fuzz_targets/json_parse.rs) | `ofw-json` | The target feeds arbitrary bytes to `ofw_json::parse` with default limits. It checks that parsing never panics and checks every error offset. It checks that printing then parsing round-trips every accepted value. |
| [`http_response`](fuzz_targets/http_response.rs) | `ofw-http` | The target feeds arbitrary bytes as a server response to a fixed `GET` through `ofw_http::exchange` with default limits. It checks that parsing never panics or reads past the given bytes. It checks that every accepted response stays within the limits. |
| [`ws_frames`](fuzz_targets/ws_frames.rs) | `ofw-ws` | The target feeds arbitrary bytes as server frames after a valid handshake through `ofw_ws::WebSocket` with default limits. It reads messages until an error. It checks that reading never panics, stops reading once its input ends and keeps every message within the limits. |
| [`font_parse`](fuzz_targets/font_parse.rs) | `ofw-font` | The target feeds arbitrary bytes to the font parser and exercises glyph lookup, outlines, kerning, drawing and text layout for accepted fonts. |
