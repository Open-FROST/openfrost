# Setup

## Requirements

- Rust 1.95.0 (pinned in `rust-toolchain.toml`), on macOS or Linux.
- A checkout of the Signer Protocol work at `/Users/Dan/frostsnap-signer` (see the workspace
  `Cargo.toml`), until it is public.

## Build and test

```sh
cargo build --workspace
cargo test --workspace
cargo test --workspace -- --ignored   # the rollback tests that wait on frostsnap#694
cargo fmt -p signer-core -p signer-desktop -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

`cargo fmt --all` also visits the frostsnap path dependencies; format our crates with `-p`.

## Run the development signer

```sh
cargo run -p signer-desktop -- --new
cargo run -p signer-desktop
```

## Contributing

Plain imperative commit messages. Keep every FROST, nonce and derivation step in `frostsnap_core`.
Write the test first.
