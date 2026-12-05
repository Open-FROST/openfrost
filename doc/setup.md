# Setup

## Requirements

You need Rust 1.95.0 on macOS or Linux. `rust-toolchain.toml` pins that version, so `rustup`
installs it on the first build.

The first build needs network access. Cargo fetches `frostsnap_core`, `frostsnap_comms`,
`frost_backup` and `frostsnap_coordinator` from branch `third-party-signers` of
`ostermayer/frostsnap`, pinned at `ebb5996`. That branch holds the code of
[frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696). OpenFROST keeps its fixes in
this public fork and plans no upstream changes to Frostsnap.

## Build

These commands build, test and lint the workspace.

```sh
cargo build --workspace
cargo test --workspace
cargo test --workspace -- --ignored   # the known failing rollback tests tracked by frostsnap#694
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

To type-check the workspace for Linux from a Mac, run these commands. You need the `rustup` line
only once.

```sh
rustup target add x86_64-unknown-linux-gnu
CC_x86_64_unknown_linux_gnu=true AR_x86_64_unknown_linux_gnu=true \
  cargo check --workspace --all-targets --target x86_64-unknown-linux-gnu
```

The stand-in C compiler skips the C code of `secp256k1-sys`, which `cargo check` never links.

## Desktop

Make the development signer, then start it again later, with these commands.

```sh
cargo run -p signer-desktop -- --new
cargo run -p signer-desktop
```

## Laptop

OpenFROST parked the laptop signer, and it isn't for real funds. Run it with this command.

```sh
cargo run --release -p signer-laptop
```

[Its README](../crates/signer-laptop/README.md) covers the wiring, the adapters and the steps that
take the laptop offline.

## Wallet

OpenFROST Wallet is a separate workspace in `wallet/`. [wallet/README.md](../wallet/README.md)
tells you how to build and check the wallet.

## Contributing

[CONTRIBUTING.md](../CONTRIBUTING.md) explains what a change needs before it can merge.
