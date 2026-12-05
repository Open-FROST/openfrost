# scripts

## Parked

The Pi signer is parked. Its code stays in the repository and still builds and tests, but no
more work is planned and it is not recommended for real funds. A Pi has no security chip, so a
stolen SD card can be attacked offline. Adding a chip required custom hardware.
The instructions below remain for experiments on signet.

[Phone signers](../doc/design/phone-signer.md) are the new reference design.

This folder holds the scripts that build OpenFROST.

| Script | Purpose |
| --- | --- |
| [`build-pi.sh`](build-pi.sh) | The build of `signer-pi` for the Raspberry Pi |

## build-pi.sh

`scripts/build-pi.sh` builds `signer-pi` for 64-bit ARM Linux in a Docker container, and puts the
binary at `target/pi/aarch64-unknown-linux-gnu/release/signer-pi`. It changes to the repository's
root itself, so you can run it by its path from any folder, on a Mac or on Linux, with Docker
running.

The container is `rust:1.95.0-bookworm`, the toolchain that `rust-toolchain.toml` pins on Debian
12. Raspberry Pi OS 12 is Debian 12, and a binary linked against its C library also runs on
Raspberry Pi OS 13. The build uses `--locked`, so it uses the exact dependencies in `Cargo.lock`.
Two Docker volumes, `openfrost-cargo-registry` and `openfrost-cargo-git`, keep cargo's downloads
between builds.

On an Apple Silicon Mac, with Docker Desktop or colima, or on a 64-bit ARM Linux computer, the
container runs natively. On an x86 computer Docker emulates ARM, which is slower.
[doc/pi-setup.md](../doc/pi-setup.md) explains how to copy the binary to a Pi.
