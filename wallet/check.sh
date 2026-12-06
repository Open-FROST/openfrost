#!/bin/sh
# This script runs every check the wallet's workspace must pass before a change merges. It runs
# from any directory.
set -eu
cd "$(dirname "$0")"

step() {
  printf '\n== %s\n' "$1"
}

# The allowlist goes first, so a crate outside allowed-crates.txt fails the check before its build
# script or proc macros run. cargo tree resolves the crates without building a single crate.
step "Allowed crates"
tree_args="-e normal,build,dev --target all --all-features --prefix none --color never"
tree_args="$tree_args --offline --locked"

# The allowlist test must build no other crate, so ofw-lockcheck may have no dependency of any
# kind.
own=$(cargo tree -p ofw-lockcheck $tree_args)
deps=$(printf '%s\n' "$own" | sed 1d)
if [ -n "$deps" ]; then
  echo "ofw-lockcheck must have no dependencies, but it depends on the crates below." >&2
  printf '%s\n' "$deps" >&2
  exit 1
fi

# A crate with no source in Cargo.lock passes the allowlist as a workspace member. cargo tree
# names each crate's path, so every crate with a path must be a member. A path dependency from
# outside the workspace, or a [patch] in use that points at a path, fails this step. Cargo.lock
# keeps an unused patch under [[patch.unused]], which nothing builds. awk is the pipe's
# last command, so set -e still stops the script when awk fails.
members=$(cargo tree --workspace $tree_args --depth 0)
crates=$(cargo tree --workspace $tree_args)
strangers=$(printf '%s\n' "$crates" | MEMBERS="$members" awk '
  BEGIN {
    n = split(ENVIRON["MEMBERS"], lines, "\n")
    for (i = 1; i <= n; i++) member[lines[i]] = 1
  }
  { sub(/ \(\*\)$/, "") }
  index($0, " (/") && !($0 in member) && !seen[$0]++ { print }
')
if [ -n "$strangers" ]; then
  echo "Each crate below comes from a path but isn't a workspace member." >&2
  printf '%s\n' "$strangers" >&2
  exit 1
fi

cargo test -p ofw-lockcheck --offline --locked --test allowlist

# ofw-secret's drop-hook feature lets tests read a Secret's buffer after its wipe, so only a
# [dev-dependencies] entry may enable the feature. With resolver 2, a build without
# dev-dependencies resolves its features apart from the features of dev-dependencies. Matching
# only -f '{f}' ignores checkout paths that contain the feature's name. One call checks every
# feature of every member but ofw-secret, and the second checks ofw-secret's default features. On
# a hit, the script prints the package names and features and exits. This step builds no crate.
check_no_drop_hook() {
  features=$(cargo tree "$@" -e normal,build --target all --prefix none --color never \
    --offline --locked -f '{f}')
  case "$features" in
  *drop-hook*)
    echo "A normal build turns on ofw-secret's test-only drop-hook feature." >&2
    cargo tree "$@" -e normal,build --target all --prefix none --color never \
      --offline --locked -f '{p} {f}' >&2
    exit 1
    ;;
  esac
}

step "Test hooks"
check_no_drop_hook --workspace --exclude ofw-secret --all-features
check_no_drop_hook -p ofw-secret

# cargo-vet checks that every vendored crate has an audit, a trusted publisher or an exemption
# in the records under supply-chain/. An exemption records a gap in review. The allowlist still
# decides which crates may appear in Cargo.lock. cargo-vet reads the lockfile and builds no crate.
# --frozen keeps it off the network, so it checks against the imports in imports.lock.
step "Audits"
if ! cargo vet --version >/dev/null 2>&1; then
  echo "cargo-vet is missing. Install it with cargo install cargo-vet --locked." >&2
  exit 1
fi
cargo vet --locked --frozen

step "Format"
cargo fmt --all -- --check

# Clippy, the tests and rustdoc below run with --all-features, which enables the drop-hook
# feature. This step runs Clippy and rustdoc with default features, the configuration that ships,
# with warnings denied.
step "Default features"
cargo clippy --workspace --offline --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --offline --locked

step "Clippy"
cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings

step "Tests"
cargo test --workspace --all-features --offline --locked
# ofw-raster includes release-only clip tests that run without debug assertions.
cargo test -p ofw-raster --release --offline --locked

step "Docs"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --offline --locked

printf '\nEvery check passed.\n'
