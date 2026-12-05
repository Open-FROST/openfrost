# Fuzz

This workspace holds the `cargo-fuzz` targets for OpenFROST Wallet's parsers in `wallet/crates/`.
It is a workspace of its own, separate from the signers' workspace and from `wallet/`, with its own
`Cargo.lock`. Its lockfile is reviewed on every change, and it isn't held to
`wallet/allowed-crates.txt` because `libfuzzer-sys` and its dependencies never link into the wallet
binary (see [doc/design/wallet.md](../../doc/design/wallet.md#dependencies) and decision 25 in
[doc/decisions.md](../../doc/decisions.md#25-the-wallet-has-no-third-party-code-beyond-three-named-exceptions)).

## Setup

Fuzzing needs a nightly Rust toolchain and `cargo-fuzz`.

```sh
rustup toolchain install nightly
cargo install cargo-fuzz --locked
```

## Run

Run these commands from `wallet-tools/fuzz/`. Because this directory doesn't sit directly inside a
parent Cargo project as `fuzz/`, pass `--fuzz-dir .` so `cargo-fuzz` reads this manifest instead of
looking at the repository root.

```sh
cargo +nightly fuzz list --fuzz-dir .
cargo +nightly fuzz run --fuzz-dir . base64_decode -- -max_total_time=60
cargo +nightly fuzz run --fuzz-dir . hex_decode -- -max_total_time=60
```

`cargo-fuzz` writes its build files, corpora and crash artifacts into `target/`, `corpus/` and
`artifacts/`, which `.gitignore` ignores.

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
| [`base64_decode`](fuzz_targets/base64_decode.rs) | `ofw-codec` | The target feeds arbitrary UTF-8 to `base64::decode`, checks that decoding never panics, checks the output length bound, checks canonical round-trip on accepted text and checks the error order. |
| [`hex_decode`](fuzz_targets/hex_decode.rs) | `ofw-codec` | The target feeds arbitrary UTF-8 to `hex::decode`, checks that decoding never panics, checks the halved output length, checks case-insensitive round-trip and checks invalid characters before odd length. |

## Planned

These phase 0 targets land once their crates merge into `wallet/crates/`. Each target gets a file
in `fuzz_targets/`, a `[[bin]]` entry and a path dependency in `Cargo.toml`.

| Target | Crate | Plan |
| --- | --- | --- |
| `json_parse` | `ofw-json` | The target will feed arbitrary bytes to `ofw_json::parse` with default limits, check that parsing never panics and check that printing then parsing round-trips every accepted value. |
| `http_response` | `ofw-http` | The target will feed arbitrary bytes as a response stream to the HTTP/1.1 parser with default limits and check that parsing never panics. |
| `ws_frames` | `ofw-ws` | The target will feed arbitrary bytes as server frames to the WebSocket reader with default limits and check that reading never panics. |
