# Contributing

Thank you for helping. This page explains how to build and test OpenFROST, and what a change needs
before it can merge. To report a vulnerability, follow [SECURITY.md](SECURITY.md) instead.

## Build

You need Rust on macOS or Linux. `rust-toolchain.toml` pins the version, so `rustup` installs it on
the first build. [doc/setup.md](doc/setup.md) has the details, including how to build the Pi
signer, which is parked and not recommended for real funds, and how to check the Linux build from a Mac.

These commands build, test and lint the workspace. Run all of them before you open a pull request.

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo doc --workspace --no-deps
```

`cargo doc` must print no warnings. The library crates warn on any public item without a doc
comment.

OpenFROST Wallet is a separate workspace in `wallet/`, with vendored crates and builds that never
reach the network. A change to the wallet also needs `wallet/check.sh` to pass.
[wallet/README.md](wallet/README.md) explains the checks and the steps that bring in a new crate.

The two ignored tests in `crates/signer-core/tests/nonce_safety.rs` fail until
the rollback problem tracked by [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)
is fixed in the pinned fork.
`cargo test --workspace -- --ignored` runs those two tests.

The Pi signer's tests compare 16 of its screens with PNGs in `crates/signer-pi/tests/screens/`.
After you change one of those screens on purpose, draw its snapshot again with this command, and
look at the new PNG before you add it to a commit.

```sh
UPDATE_SCREENS=1 cargo test -p signer-pi --test screens
```

## Changes

- **Tests.** Every change comes with tests, written before the code where that is possible. A bug
  fix comes with a test that fails without the fix.
- **Docs.** Every change that alters behaviour, a command, a file path or a constant updates the
  docs that describe what changed. [doc/README.md](doc/README.md) lists every doc. A change of
  design adds an entry to [doc/decisions.md](doc/decisions.md).
- **FROST code.** Every FROST, nonce and wallet-key step stays in `frostsnap_core`. This
  repository adds only what a signer needs around it, such as its link, its screens and its sealed
  state.
- **Secrets in memory.** Any component that touches key material needs a reviewed "Secrets in
  memory" section in its design before code. Name each secret, where copies can live, how long
  they live, how they are wiped, and the limits of those protections.
- **Security rules.** A change keeps the rules in
  [the signer-core README](crates/signer-core/README.md#security-rules). A signer shows the user
  what it is about to do before it acts, saves nonce state before a share leaves, and never uses a
  nonce twice.
- **Commits.** Each commit is one logical step, and the tests pass at every commit. Write the
  message as a plain imperative sentence, such as "Lock the state directory itself, not its
  header", with a body that explains why when the reason isn't obvious.

## Writing

The docs, the doc comments and every string a signer shows its user follow these rules. Code,
identifiers and code blocks are exempt.

- Write full sentences, each with a subject and a verb. A fragment such as "Early." is not a
  sentence.
- Don't use verb phrases as labels, such as "Runs on" or "Shows you" in a table.
- Don't start a sentence or a bullet with a "Label:" lead-in. A bold run-in label ends with a
  period, as in "**Cable.** The cable is…".
- Give a list a short title, such as "Roadmap", in place of a sentence that only points at the
  list.
- Don't use semicolons.
- Name the action, and don't use a stand-in such as "as firmware does" in its place.
- End every sentence on a word that carries meaning, such as a noun or a main verb. A pronoun such
  as "it" or "that", or an auxiliary such as "be" or "does", never ends a sentence.
- Leave out filler and marketing words, such as seamless, robust, powerful, simply, just, easy and
  out of the box.
- Leave out em-dash asides, "not X but Y" flourishes, rhetorical questions, exclamation marks and
  emoji.
- Use one-word headings and table headers where one word is enough.
- Say "manufacturer", never "maker". Code identifiers keep their names, such as the
  announcement's `maker` field, which holds the manufacturer.
- Say "device password", never "passphrase". [doc/glossary.md](doc/glossary.md) explains why, and
  gives every term one meaning.

## License

OpenFROST is released under the [MIT license](LICENSE). By contributing, you agree that your
contribution is released under the same license.
