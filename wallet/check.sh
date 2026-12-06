#!/bin/sh
# This script runs every check the wallet's workspace must pass before a change merges. It runs
# from any directory.
set -eu
# A CDPATH from the caller's environment could send a relative cd to another folder.
unset CDPATH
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
# names each crate's path, so every crate with a path must be a member or a patched copy of a
# published crate. A patched copy must sit at patches/<name>-<version>, and allowed-crates.txt
# must list it with that folder as its source. Any other path dependency, or a [patch] in use that
# points at any other path, fails this step. Every member's name starts with ofw-, and a later
# rule refuses any crate outside the workspace that depends on a member, so a member can't stand
# in for a patch or a published crate that such a crate uses. Cargo.lock keeps an unused patch
# under [[patch.unused]], which nothing builds. awk is the pipe's last command, so set -e still
# stops the script when awk fails. A missing list leaves every patched copy unlisted, so it fails
# too.
members=$(cargo tree --workspace $tree_args --depth 0)
crates=$(cargo tree --workspace $tree_args)

# cargo tree prints a path as it is, so a line break in a member's path would split the member's
# line and let a part pass for another member. A second listing names each member by a constant
# word, so the two counts differ when a path holds a line break. That format must stay a constant
# word, because a format that prints the path would split the same way. The awks here find a
# path by " (/", so each member's line must also hold a Unix path.
unnamed=$(cargo tree --workspace $tree_args --depth 0 -f member)
lines=$(printf '%s\n' "$members" | awk 'NF { n++ } END { print n + 0 }')
unix=$(printf '%s\n' "$members" | awk 'index($0, " (/") { n++ } END { print n + 0 }')
count=$(printf '%s\n' "$unnamed" | awk 'NF { n++ } END { print n + 0 }')
if [ "$lines" != "$count" ] || [ "$unix" != "$count" ]; then
  echo "cargo tree lists $count workspace members in $lines lines, $unix of them with a Unix" >&2
  echo "path. A member's path or the checkout's path holds a line break, or the path isn't a" >&2
  echo "Unix path." >&2
  exit 1
fi
strangers=$(printf '%s\n' "$crates" | MEMBERS="$members" PATCHES="$(pwd -P)/patches" awk '
  BEGIN {
    n = split(ENVIRON["MEMBERS"], lines, "\n")
    for (i = 1; i <= n; i++) member[lines[i]] = 1
    while ((getline line < "allowed-crates.txt") > 0) {
      split(line, word, " ")
      listed[word[1] " " word[2] " " word[3]] = 1
    }
  }
  { sub(/ \(\*\)$/, "") }
  index($0, " (/") && !seen[$0]++ {
    if ($0 in member) {
      if ($1 !~ /^ofw-/) print
      next
    }
    version = substr($2, 2)
    folder = "patches/" $1 "-" version
    at_folder = ($0 == $1 " " $2 " (" ENVIRON["PATCHES"] "/" $1 "-" version ")")
    if (!at_folder || !(($1 " " version " " folder) in listed)) print
  }
')
if [ -n "$strangers" ]; then
  echo "Each crate below comes from a path but isn't a workspace member or a listed patch, or" >&2
  echo "it is a member whose name doesn't start with ofw-." >&2
  printf '%s\n' "$strangers" >&2
  exit 1
fi

# ofw-lockcheck's own tests run here too, so a change that weakens its reading of Cargo.lock fails
# this step before anything else builds.
cargo test -p ofw-lockcheck --offline --locked

# The patches in use, as name and version: the path crates that aren't members, which the check
# above accepted only at patches/<name>-<version>. Cargo gives each name, so no step below reads
# a name from a manifest.
patched=$(printf '%s\n' "$crates" | MEMBERS="$members" awk '
  BEGIN {
    n = split(ENVIRON["MEMBERS"], lines, "\n")
    for (i = 1; i <= n; i++) member[lines[i]] = 1
  }
  { sub(/ \(\*\)$/, "") }
  index($0, " (/") && !($0 in member) && !seen[$0]++ { print $1 " " substr($2, 2) }
')

# The awks below read Cargo.lock in the form Cargo writes it, and rely on two checks for that.
# The allowlist test above accepts in a package only the keys Cargo writes, each with a plain
# string or a dependency array in Cargo's layout, and it refuses a [replace]. It still accepts
# CRLF line ends, a padded table header, and any other line in [metadata] or [[patch.unused]],
# each of which could hide a table from an awk or add one. So this step refuses a carriage
# return, a table header other than the three Cargo writes, and a multi-line string. TOML allows
# only a space or a tab before a header, and the rule names both, since some awks lack
# [:space:]. It also refuses a path source, which could name a member in a dependency entry that
# the stand-in rule reads as a published crate. Cargo writes none of these in a lockfile that
# ofw-lockcheck accepts. Each rule looks only where its form takes effect. No string Cargo writes
# holds a double quote, three single quotes inside a package's string open nothing, and a path
# source counts only as a package's source or an entry's source, so a git URL in a package that
# holds such text still passes.
lock_form=$(awk -v quote="'" '
  /\r/ { print NR ": a carriage return"; next }
  /^\[/ { package = ($0 == "[[package]]") }
  index($0, "\"\"\"") || (!package && index($0, quote quote quote)) {
    print NR ": a multi-line string"; next
  }
  /^source = "path\+/ || /^ "[^ ]+ [^ ]+ \(path\+/ { print NR ": a path source"; next }
  /^[ \t]*\[/ && $0 != "[[package]]" && $0 != "[metadata]" && $0 != "[[patch.unused]]" {
    print NR ": " $0
  }
' Cargo.lock)
if [ -n "$lock_form" ]; then
  echo "Cargo.lock holds the lines below, in a form Cargo doesn't write." >&2
  printf '%s\n' "$lock_form" >&2
  exit 1
fi

# A crate that isn't a member can depend on a member only through a [patch] that points at the
# member, so Cargo.lock may hold no such dependency, whatever the member's name. The awk decides
# at the end of each package, so the order of the package's keys doesn't matter. A package is a
# member when it has a member's name and version and no source. A dependency entry names a
# member when it has no source and either no version or the member's.
stand_ins=$(MEMBERS="$members" awk '
  function finish(entry, k, part) {
    if (package && !(name in member && version == member[name] && !source)) {
      for (entry in deps) {
        k = split(entry, part, " ")
        if ((part[1] in member) && (k == 1 || (k == 2 && part[2] == member[part[1]])))
          print name, part[1]
      }
    }
    package = 0; name = ""; version = ""; source = 0; split("", deps)
  }
  BEGIN {
    n = split(ENVIRON["MEMBERS"], lines, "\n")
    for (i = 1; i <= n; i++) if (split(lines[i], word, " ")) member[word[1]] = substr(word[2], 2)
  }
  /^\[/ { finish(); package = ($0 == "[[package]]"); next }
  package && $1 == "name" { name = $3; gsub(/"/, "", name) }
  package && $1 == "version" { version = $3; gsub(/"/, "", version) }
  package && $1 == "source" { source = 1 }
  package && /^ "/ { entry = $0; gsub(/^ "|",?$/, "", entry); deps[entry] = 1 }
  END { finish() }
' Cargo.lock)
if [ -n "$stand_ins" ]; then
  echo "Each crate below isn't a workspace member but depends on the member after it." >&2
  printf '%s\n' "$stand_ins" >&2
  exit 1
fi

# Cargo checks no checksum for a crate from a path, so this step pins each patch. patches/ holds
# one folder for each patch in use and nothing else, and no symbolic link, which could point the
# checked path and the built path at different files. In each folder, every name holds only
# letters, digits, dots, dashes and underscores, and no part starts with a dash, so every list
# below has one line per file and shasum never reads a name as standard input. SHA256SUMS must
# name every file with a SHA-256 sum, and each file must match it. Each file but Cargo.toml must
# also match the published crate's hash in the patch's .cargo-checksum.json, and the folder may
# hold no file that the published crate lacks, apart from SHA256SUMS. So a patch changes only its
# manifest, and a change to the manifest or to the published hashes fails here until SHA256SUMS
# changes with it, in review. The manifest may name no path outside its folder, and it may hold
# no backslash or multi-line string, which could spell such a path in a form this check can't see.
step "Patches"
if ! command -v shasum >/dev/null 2>&1; then
  echo "shasum is missing. It comes with Perl on Linux and with macOS." >&2
  exit 1
fi
expected=$(printf '%s\n' "$patched" | awk 'NF { print "patches/" $1 "-" $2 }' | LC_ALL=C sort)
present=""
if [ -e patches ] && [ ! -d patches ]; then
  echo "patches must be a folder." >&2
  exit 1
fi
if [ -e patches ] || [ -L patches ]; then
  links=$(find patches -type l)
  if [ -n "$links" ]; then
    echo "patches/ holds the symbolic links below." >&2
    printf '%s\n' "$links" >&2
    exit 1
  fi
  present=$(find patches -mindepth 1 -maxdepth 1 | LC_ALL=C sort)
fi
if [ "$present" != "$expected" ]; then
  echo "patches/ must hold one folder for each patch in use and nothing else." >&2
  printf 'It holds:\n%s\nIn use:\n%s\n' "$present" "$expected" >&2
  exit 1
fi
for patch in $expected; do
  (
    cd "$patch"
    odd=$(LC_ALL=C find . \( -name '*[!A-Za-z0-9_.-]*' -o -name '-*' -o \
      \( ! -type d ! -type f \) \) -print)
    if [ -n "$odd" ]; then
      echo "$patch holds the entries below, whose names aren't plain or that aren't files." >&2
      printf '%s\n' "$odd" >&2
      exit 1
    fi
    if grep -qvE '^[0-9a-f]{64}  [^ ]' SHA256SUMS; then
      echo "$patch/SHA256SUMS holds a line that isn't a SHA-256 sum and a path." >&2
      exit 1
    fi
    if grep -nE "\.\.|[\"']/|[\"'][A-Za-z]:|\\\\|\"\"\"|'''" Cargo.toml; then
      echo "$patch/Cargo.toml holds two dots, a quote before a slash or a drive letter, a" >&2
      echo "backslash or a multi-line string. A patch manifest may hold none, so no path can" >&2
      echo "leave the folder." >&2
      exit 1
    fi
    # .cargo-checksum.json must be the one line Cargo writes, with no comma, quote or backslash
    # in a path, so that the parse below drops no entry:
    # {"files":{"<path>":"<sha256>",...},"package":"<sha256>"}.
    entry='"[^",\\]+":"[0-9a-f]{64}"'
    shape="^\\{\"files\":\\{$entry(,$entry)*\\},\"package\":\"[0-9a-f]{64}\"\\}\$"
    if [ "$(grep -c '' .cargo-checksum.json)" != 1 ] ||
      ! grep -qE "$shape" .cargo-checksum.json; then
      echo "$patch/.cargo-checksum.json isn't in the form Cargo writes." >&2
      exit 1
    fi
    published=$(sed -e 's/^{"files":{//' -e 's/},"package":"[0-9a-f]*"}$//' .cargo-checksum.json |
      tr ',' '\n' | sed -n 's/^"\([^"]*\)":"\([0-9a-f]\{64\}\)"$/\2  \1/p')
    found=$(find . ! -type d | sed 's|^\./||' | LC_ALL=C sort)
    pinned=$( (sed 's/^[0-9a-f]*  //' SHA256SUMS && echo SHA256SUMS) | LC_ALL=C sort)
    from_crate=$( (printf '%s\n' "$published" | sed 's/^[0-9a-f]*  //' &&
      echo .cargo-checksum.json && echo SHA256SUMS) | LC_ALL=C sort)
    if [ "$found" != "$pinned" ] || [ "$found" != "$from_crate" ]; then
      echo "$patch's files, SHA256SUMS and the published crate differ in the names below." >&2
      printf '%s\n' "$found" -- "$pinned" -- "$from_crate" | awk '
        BEGIN { list = 0 }
        $0 == "--" { list++; next }
        { seen[$0] = seen[$0] list }
        END {
          for (name in seen) {
            if (seen[name] == "012") continue
            printf "%s:%s%s%s\n", name, (index(seen[name], "0") ? " in the folder" : ""),
              (index(seen[name], "1") ? " in SHA256SUMS" : ""),
              (index(seen[name], "2") ? " in the published list" : "")
          }
        }
      ' >&2
      exit 1
    fi
    # Plain names keep the found list unique, so equal lists hold no repeated name. This check
    # holds that even if a name ever slipped past the plain-name test.
    if [ -n "$(printf '%s\n' "$found" | uniq -d)" ]; then
      echo "$patch names one file twice in its lists." >&2
      exit 1
    fi
    # Both lists now name exactly the files in this folder, so hashing reads no other file.
    shasum -a 256 --quiet --strict -c SHA256SUMS
    printf '%s\n' "$published" | grep -v '^[0-9a-f]\{64\}  Cargo\.toml$' |
      shasum -a 256 --quiet --strict -c -
  )
done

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

# cargo-vet trusts a crate from a path as the wallet's own code unless an audit-as-crates-io policy
# says otherwise. Every patch in use must be among the crates cargo-vet vets, so a patch needs that
# policy and an audit or exemption of the published crate. cargo-vet's own report gives the list,
# by name and version. A crate with a source and the same name and version as a patch would put
# that name and version in the report alone, so a patch may have no such twin in Cargo.lock.
# Each awk is its own assignment or the pipe's last command, so set -e stops the script when
# either fails.
sourced=$(awk '
  /^\[/ {
    if (package && source) print name " " version
    package = ($0 == "[[package]]"); name = ""; version = ""; source = 0; next
  }
  package && $1 == "name" { name = $3; gsub(/"/, "", name) }
  package && $1 == "version" { version = $3; gsub(/"/, "", version) }
  package && $1 == "source" { source = 1 }
  END { if (package && source) print name " " version }
' Cargo.lock)
twins=$(printf '%s\n' "$sourced" | PATCHED="$patched" awk '
  BEGIN {
    n = split(ENVIRON["PATCHED"], lines, "\n")
    for (i = 1; i <= n; i++) patch[lines[i]] = 1
  }
  $0 in patch { print }
')
if [ -n "$twins" ]; then
  echo "Cargo.lock also holds the patched crates below from a source, which the patch forbids." >&2
  printf '%s\n' "$twins" >&2
  exit 1
fi
# The report goes into its own assignment, so a failing cargo vet stops the script here.
report=$(cargo vet --locked --frozen --output-format=json)
vetted=$(printf '%s\n' "$report" | awk '
  $0 ~ /^ *"conclusion": "success",?$/ { success = 1 }
  success && $1 == "\"name\":" { gsub(/[",]/, "", $2); name = $2 }
  success && $1 == "\"version\":" && name != "" { gsub(/[",]/, "", $2); print name " " $2; name = "" }
')
unvetted=$(printf '%s\n' "$patched" | VETTED="$vetted" awk '
  BEGIN {
    n = split(ENVIRON["VETTED"], lines, "\n")
    for (i = 1; i <= n; i++) vetted[lines[i]] = 1
  }
  NF && !($0 in vetted) { print }
')
if [ -n "$unvetted" ]; then
  echo "cargo-vet doesn't vet the patches below. Each needs audit-as-crates-io = true in its" >&2
  echo "policy in supply-chain/config.toml." >&2
  printf '%s\n' "$unvetted" >&2
  exit 1
fi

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
