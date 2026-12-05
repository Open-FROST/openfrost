# Setup

The root workspace still builds and tests the parked Pi and laptop signers. No more work is
planned on either signer, and neither is recommended for real funds. Their build instructions
remain below. [Phone signers](design/phone-signer.md) are planned for Android and iPhone.

## Requirements

You need Rust 1.95.0 on macOS or Linux. `rust-toolchain.toml` pins that version, so `rustup`
installs it on the first build.

The first build also needs network access. Cargo fetches `frostsnap_core`, `frostsnap_comms`,
`frost_backup` and `frostsnap_coordinator` from branch `third-party-signers` of
`ostermayer/frostsnap`, pinned at `ebb5996` (originally submitted as
[frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696)). OpenFROST keeps fixes in this
public fork and no longer plans upstream changes to Frostsnap.

## Build

These commands build, test and lint the workspace.

```sh
cargo build --workspace
cargo test --workspace
cargo test --workspace -- --ignored   # the known failing rollback tests tracked by frostsnap#694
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

To only type-check for the Pi, run these commands. The `rustup` line is needed once. The
stand-in C compiler skips `secp256k1-sys`'s C code, which `cargo check` never links.

```sh
rustup target add aarch64-unknown-linux-gnu
CC_aarch64_unknown_linux_gnu=true AR_aarch64_unknown_linux_gnu=true \
  cargo check -p signer-pi --target aarch64-unknown-linux-gnu
```

## Laptop

Run the laptop signer with this command.

```sh
cargo run --release -p signer-laptop
```

[Its README](../crates/signer-laptop/README.md) covers wiring, adapters and taking the laptop
offline.

To type-check the workspace for Linux from a Mac, run these commands, with the `rustup` line once.

```sh
rustup target add x86_64-unknown-linux-gnu
CC_x86_64_unknown_linux_gnu=true AR_x86_64_unknown_linux_gnu=true \
  cargo check --workspace --all-targets --target x86_64-unknown-linux-gnu
```

## Desktop

Make the development signer, then start it again later, with these commands.

```sh
cargo run -p signer-desktop -- --new
cargo run -p signer-desktop
```

## Contributing

[CONTRIBUTING.md](../CONTRIBUTING.md) explains what a change needs before it can merge.
