# Setup

## Requirements

- Rust 1.95.0 (pinned in `rust-toolchain.toml`), on macOS or Linux.
- Network access on the first build: cargo fetches `frostsnap_core`, `frostsnap_comms`, `frost_backup` and
  `frostsnap_coordinator` from branch `third-party-signers` of `ostermayer/frostsnap`, pinned at `ebb5996`
  (the draft PR [frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696)).

## Build and test

```sh
cargo build --workspace
cargo test --workspace
cargo test --workspace -- --ignored   # the rollback tests that wait on frostsnap#694
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

After changing a Pi screen on purpose, redraw its snapshot with this command and look at the
diff.

```sh
UPDATE_SCREENS=1 cargo test -p signer-pi --test screens
```

## Raspberry Pi

Build the Pi signer with this script.

```sh
scripts/build-pi.sh
```

It builds `signer-pi` for 64-bit ARM Linux in a Docker container, natively on an Apple Silicon
Mac. To set up a Pi, see [pi-setup.md](pi-setup.md).

To only type-check for the Pi, `cargo check --target aarch64-unknown-linux-gnu` needs a C
compiler for that target, because `secp256k1-sys` builds C. Set `CC_aarch64_unknown_linux_gnu`
and `AR_aarch64_unknown_linux_gnu` to one, such as Homebrew's `clang` with
`CFLAGS_aarch64_unknown_linux_gnu=--target=aarch64-linux-gnu` and a sysroot.

## Run the development signer

```sh
cargo run -p signer-desktop -- --new
cargo run -p signer-desktop
```

## Contributing

Plain imperative commit messages. Keep every FROST, nonce and derivation step in `frostsnap_core`.
Write the test first.
