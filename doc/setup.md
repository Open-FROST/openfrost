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
cargo fmt -p signer-core -p signer-desktop -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

`cargo fmt --all` also visits the frostsnap path dependencies, so format our crates with `-p`.

## Run the development signer

```sh
cargo run -p signer-desktop -- --new
cargo run -p signer-desktop
```

## Contributing

Plain imperative commit messages. Keep every FROST, nonce and derivation step in `frostsnap_core`.
Write the test first.
