#!/bin/sh
# Builds signer-pi for the Raspberry Pi (64-bit ARM Linux) in a Docker container, on a Mac or on
# Linux. The binary lands in target/pi/aarch64-unknown-linux-gnu/release/signer-pi.
#
# On an Apple Silicon Mac (Docker Desktop, or colima) the container runs natively. Elsewhere
# Docker emulates ARM, which is slower but works.
set -eu
cd "$(dirname "$0")/.."

# Raspberry Pi OS 12 is built on Debian 12, and a binary linked against Debian 12's C library
# also runs on Raspberry Pi OS 13. The Rust version matches rust-toolchain.toml.
IMAGE=rust:1.95.0-bookworm
TARGET=aarch64-unknown-linux-gnu

docker run --rm --platform linux/arm64 \
  --volume "$PWD":/work --workdir /work \
  --volume openfrost-cargo-registry:/usr/local/cargo/registry \
  --volume openfrost-cargo-git:/usr/local/cargo/git \
  --env CARGO_TARGET_DIR=/work/target/pi \
  "$IMAGE" \
  cargo build --release --locked -p signer-pi --target "$TARGET"

echo "Built target/pi/$TARGET/release/signer-pi"
