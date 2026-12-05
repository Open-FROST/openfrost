# OpenFROST Wallet

This workspace holds OpenFROST Wallet, the reference desktop wallet. The wallet is at phase 0, so
it has no app yet. [doc/design/wallet.md](../doc/design/wallet.md) has the design, and decisions
25 to 27 in [doc/decisions.md](../doc/decisions.md) give the reasons behind its dependency rules.

The workspace is separate from the signers' workspace, with its own `Cargo.lock`.
`.cargo/config.toml` takes every crate from `vendor/` and turns off Cargo's network access, so
builds never reach the network. `cargo vendor` copies every crate from outside the repository
into `vendor/`.

## Build

Run these commands from `wallet/`.

```sh
cargo build --offline --locked
cargo test --workspace --offline --locked
```

## Check

`check.sh` runs every check a change needs before it merges. It checks the allowed crates first,
then their audits, then runs rustfmt, and runs Clippy, the tests and rustdoc with every feature
enabled. rustdoc must print no warnings. Run it from `wallet/`.

```sh
./check.sh
```

The audit check needs cargo-vet, a tool that never becomes a dependency of the wallet. Install it
once with this command.

```sh
cargo install cargo-vet --locked
```

## Crates

No crate from outside this repository may appear in `Cargo.lock` unless `allowed-crates.txt`
lists its name, exact version and source. Workspace members need no line. Each line of the list
holds one crate, with its reason after a `#`. A crate from crates.io needs no source on its line.
A crate from anywhere else, such as a git repository, ends its line with the source exactly as
`Cargo.lock` writes the source, so a fork can't stand in for a listed crate.

```text
sha1 0.10.7  # SHA-1 for the WebSocket handshake (RFC 6455), RustCrypto
frostsnap_core 0.1.0 git+https://github.com/ostermayer/frostsnap?rev=<rev>#<rev>  # protocol core
```

`ofw-lockcheck` reads both files, and its `allowlist` test fails when `Cargo.lock` holds a crate
the list doesn't name, and when the list holds a line for a crate `Cargo.lock` doesn't hold. A
crate with no source passes the test as a workspace member, so `check.sh` first checks that every
crate with a path really is a member. A path dependency from outside the workspace, or a `[patch]`
in use that points at a path, fails that check. `check.sh` also
checks that `ofw-lockcheck` itself has no dependencies, and runs all of these checks before
anything else builds, so a crate outside the list never gets to run its build script or proc
macros. A crate comes in only under one of the three exceptions in
[the design](../doc/design/wallet.md#dependencies).

## Audits

`supply-chain/` records, for every vendored crate, an audit, a trusted publisher or an exemption,
and `check.sh` fails on a crate in `Cargo.lock` with no such record.

- `config.toml` names the published audits the wallet imports, from Mozilla, Google, Bytecode
  Alliance and the Zcash Foundation.
- `imports.lock` pins the imported audits the wallet's crates need, so `check.sh` checks them
  without the network.
- `config.toml` also lists exemptions: vendored crates that no imported audit covers and that no
  maintainer has audited yet. An exemption records an honest gap, not a review. Each one stays
  until a maintainer reads that crate and records an audit in `audits.toml` under their own name.
- `audits.toml` also holds one trusted publisher. `libc` is the Rust project's own binding to the
  C library, far too large to review line by line, so the wallet trusts its publisher. Mozilla
  and Bytecode Alliance trust the same publisher. A trust entry covers the releases published
  between its start and end dates, and `cargo vet trust` sets the end at most a year ahead. A
  `libc` release after the end date needs a new entry from `cargo vet trust`.

## Vendoring

1. Add a new crate to a member's `Cargo.toml` by name, with default features off.
2. Run this command from `wallet/`. It updates `Cargo.lock` and copies every new crate into
   `vendor/`. This command and the cargo-vet commands in steps 6 and 7 use the network.

   ```sh
   cargo vendor --config net.offline=false
   ```

3. For a crate from a git repository, the command also prints a `[source."git+…"]` table. Copy
   that table into `.cargo/config.toml`, so builds take the crate from `vendor/` and not from
   Cargo's cache.
4. Add a line to `allowed-crates.txt` for the crate and for each new crate it brings, with the
   reason.
5. Review the new code in `vendor/`, including build scripts and proc macros, and the change to
   `Cargo.lock`.
6. Run `cargo vet` from `wallet/`. It fetches imported audits and checks coverage. If vetting
   fails, it suggests full or delta reviews that would close the gaps and leaves `imports.lock`
   unchanged. It updates `imports.lock` when vetting passes.
7. Record each completed review with `cargo vet certify`, with a note that says what the review
   covered. This command also fetches imported audits and can update `imports.lock` as it
   records the audit, even if other crates still need review. It removes exemptions the audit
   makes unnecessary. Run `cargo vet` again to check that coverage passes before the offline checks.
8. Run `./check.sh`.

An update follows the same steps, and the review covers the diff in `vendor/`.

When `cargo vet` passes, `cargo vet suggest` shows the remaining review backlog by temporarily
ignoring exemptions, except those marked `suggest = false`. Use `cargo vet` to diagnose failing
vetting checks.
