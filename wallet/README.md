# OpenFROST Wallet

This workspace holds OpenFROST Wallet, the reference desktop wallet. Phase 1 includes a
[macOS demo](../doc/modules/ofw-app.md) with fake data. It shows transactions, coins,
payment requests, address lookup, signer details, settings and a simulated signing flow.
Settings previews wallet exports and label imports in memory. In Send,
choose **Fill example** to try a payment. Broadcast changes only the open fixture.
The macOS bridge still needs to follow
text size and reduced motion preferences. Phase 2 will connect real signet data.

Run `cargo run --offline --locked -p ofw-app --example demo` from this directory on macOS.
Never send funds to the demo addresses. The demo has no signing keys and saves no changes.

[doc/design/wallet.md](../doc/design/wallet.md) has the design. Decisions 25 to 27 in
[doc/decisions.md](../doc/decisions.md) explain the dependency rules.

The workspace is separate from the signers' workspace, with its own `Cargo.lock`.
`.cargo/config.toml` takes every crate from `vendor/` and turns off Cargo's network access, so
builds never reach the network. `cargo vendor` copies every crate from outside the repository
into `vendor/`. A patched copy of a published crate sits in `patches/` instead (see "Patches").

## Build

Run these commands from `wallet/`.

```sh
cargo build --offline --locked
cargo test --workspace --offline --locked
```

## Check

`check.sh` runs, in this order, every check that a change needs before it merges.

1. It checks the allowed crates.
2. It checks each patch in `patches/` against its `SHA256SUMS` and the published crate's hashes.
3. It checks that no normal build enables `ofw-secret`'s test-only `drop-hook` feature, through
   another member's features or through `ofw-secret`'s default features.
4. It checks the audits of the allowed crates.
5. It runs rustfmt.
6. It runs Clippy and rustdoc with default features, the configuration that ships, with warnings
   denied.
7. It runs Clippy, the tests and rustdoc with every feature enabled, and runs the `ofw-raster`
   tests in release mode.

rustdoc must print no warnings. Run `check.sh` from `wallet/`. It reads Unix paths, so it runs
on macOS and Linux and fails on any other path form.

```sh
./check.sh
```

The audit check needs cargo-vet, a tool that never becomes a dependency of the wallet. Install
cargo-vet once with this command.

```sh
cargo install cargo-vet --locked
```

## Crates

`Cargo.lock` may hold a crate from outside this repository only when `allowed-crates.txt` lists
the crate's name, exact version and source. Workspace members need no line. Each line of the list
holds one crate, with its reason after a `#`. A crate from crates.io needs no source on its line.
A crate from anywhere else, such as a git repository, ends its line with the source. The line
gives the source exactly as `Cargo.lock` writes the source, so a fork can't replace a listed crate.

```text
sha1 0.10.7  # SHA-1 for the WebSocket handshake (RFC 6455), RustCrypto
frostsnap_core 0.1.0 git+https://github.com/ostermayer/frostsnap?rev=<rev>#<rev>  # protocol core
```

`ofw-lockcheck` reads both files. Its `allowlist` test fails when `Cargo.lock` holds a crate that
the list doesn't name. The test also fails when the list holds a line for a crate that
`Cargo.lock` doesn't hold.

A crate with no source passes the test as a workspace member. `check.sh` therefore first checks
that every crate with a path is a workspace member or a listed patch (see "Patches"), that
every member's name starts with `ofw-`, and that no crate outside the workspace depends on a
member. Any other path dependency, or a `[patch]` in use that points at any other path, fails
that check. The stand-in check reads `Cargo.lock` in the form that Cargo writes. `ofw-lockcheck`
accepts in a package only the keys Cargo writes, in Cargo's layout, and `check.sh` refuses
CRLF line ends, a padded table header, a multi-line string and a path source. It also refuses a
member whose path holds a line break, which would split the member's line in `cargo tree`.
`.gitattributes` keeps the lockfile's LF line ends in a checkout. The wallet uses no
`[replace]`, and `ofw-lockcheck` refuses a package that one replaces.

`check.sh` also checks that `ofw-lockcheck` itself has no dependencies. It runs all of these
checks before anything else builds, so a crate outside the list never runs its build script or
proc macros.

A crate from outside the repository can enter only under one of the three exceptions in
[the design](../doc/design/wallet.md#dependencies).

## Patches

`patches/<name>-<version>` holds a published crate with a changed `Cargo.toml` and no other
change. `Cargo.toml`'s `[patch.crates-io]` builds the copy in place of the published crate, and
the workspace excludes `patches/`. Each patch needs these parts.

- A line in `allowed-crates.txt` that names the folder as its source, as in
  `hpke 0.13.0 patches/hpke-0.13.0  # reason`. Every workspace member's name starts with `ofw-`,
  and no crate outside the workspace may depend on a member, so a member can't stand in for a
  patch or for a published crate that such a crate uses. A member is the wallet's own code, which
  review covers like any other change.
- The published `.cargo-checksum.json`, unchanged. Every file but `Cargo.toml` must match it, and
  the folder may hold no other file than the ones it names, `.cargo-checksum.json` itself and
  `SHA256SUMS`.
- `SHA256SUMS`, which pins every file of the copy, `Cargo.toml` and `.cargo-checksum.json`
  included. Make it from the patch folder with
  `find . -type f ! -path ./SHA256SUMS | sed 's|^\./||' | LC_ALL=C sort | xargs shasum -a 256`.
- An `audit-as-crates-io` policy in `supply-chain/config.toml`, so cargo-vet audits the copy as
  the published crate. Its notes hold the diff against the published `Cargo.toml`. Without the
  policy, cargo-vet trusts the copy as the wallet's own code, so `check.sh` reads cargo-vet's
  report and fails on a patch that cargo-vet doesn't vet. The report names crates by name and
  version only, so `check.sh` also fails when `Cargo.lock` holds the same name and version from
  a source, whose entry would otherwise stand for the patch.

Cargo checks no checksum for a crate from a path, so `check.sh` checks all of these rules. It
takes each patch's name and version from Cargo, and `patches/` must hold one folder for each
patch in use and nothing else, so a `.DS_Store` that Finder leaves there fails the check too. It
also refuses the forms below, because each could hide a change from these rules.

- a symbolic link anywhere in `patches/`
- a file or folder name other than letters, digits, dots, dashes and underscores
- a name part that starts with a dash, or an entry that is neither a file nor a folder
- a manifest path that leaves the patch folder
- a backslash or multi-line string in a patch manifest, which could spell such a path in a hidden
  form
- a `SHA256SUMS` line that isn't a SHA-256 sum
- a `.cargo-checksum.json` in any other form than the one line Cargo writes

A change to a patch's source therefore also changes the published hashes in
`.cargo-checksum.json` and the pin in `SHA256SUMS`, and review sees both changes.

These rules leave some published crates unpatchable: a crate with a file name in other
characters, a crate that ships its own root `SHA256SUMS`, and a proc-macro crate, whose
`cargo tree` line the folder check doesn't match. The manifest test also reads text, not paths,
so two dots or a quote before a letter and a colon anywhere in a patch manifest fail it, in a
description too. Each of these cases fails the check and never passes by mistake.

Each workspace that links the patched crate, such as the signers' workspace or
`wallet-tools/fuzz`, needs the same `[patch.crates-io]` entry. Decision 27's amendment for `hpke`
records the one patch and its reason.

## Audits

`supply-chain/` records an audit, a trusted publisher or an exemption for every vendored crate.
`check.sh` fails on a crate in `Cargo.lock` that has no such record.

- `config.toml` names the published audits the wallet imports, from Mozilla, Google, Bytecode
  Alliance and the Zcash Foundation.
- `imports.lock` pins the imported audits the wallet's crates need, so `check.sh` checks them
  without the network.
- `config.toml` also lists exemptions. An exemption is a vendored crate that no imported audit
  covers and that no maintainer audited yet. An exemption records an honest gap. It isn't a
  review. Each exemption stays until a maintainer reads that crate and records an audit in
  `audits.toml` under their own name.
- `audits.toml` also holds one trusted publisher, for `libc`, the Rust project's own binding to
  the C library. `libc` is far too large to review line by line, so the wallet trusts its
  publisher. Mozilla and Bytecode Alliance trust the same publisher. A trust entry covers the
  releases published between its start and end dates. `cargo vet trust` sets the end at most a
  year ahead. A `libc` release after the end date needs a new entry from `cargo vet trust`.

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
6. Run `cargo vet` from `wallet/`. It fetches imported audits and checks coverage. On a failure,
   it suggests full or delta reviews that would close the gaps, and it leaves `imports.lock`
   unchanged. On a pass, it updates `imports.lock`.
7. Record each completed review with `cargo vet certify` and a note on what the review covered.
   This command also fetches imported audits and can update `imports.lock` as it records the
   audit, even if other crates still need review. It removes exemptions that the audit makes
   unnecessary. Run `cargo vet` again to check that coverage passes before the offline checks.
8. Run `./check.sh`.

An update follows the same steps, and the review covers the diff in `vendor/`.

`cargo vet suggest` shows the remaining review backlog after `cargo vet` passes. It ignores
exemptions for that run, except exemptions marked `suggest = false`. Use `cargo vet` to diagnose
a vetting failure.
