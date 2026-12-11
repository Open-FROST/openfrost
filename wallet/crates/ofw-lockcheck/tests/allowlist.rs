//! These tests check the wallet's own lockfile against its list of allowed crates, and check
//! `check` against fixtures cut from lockfiles Cargo wrote.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_lockcheck::{check, packages, unused, Package};

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";
const GIT_SHA1: &str = "git+https://example.com/sha1?rev=abc#abc";

/// This reads a file, relative to this crate's directory.
fn read(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("can't read {}: {error}", path.display()))
}

fn named(entries: &[&str]) -> Result<(), Vec<String>> {
    Err(entries.iter().map(|entry| entry.to_string()).collect())
}

fn package(name: &str, version: &str, source: Option<&str>) -> Package {
    Package {
        name: name.into(),
        version: version.into(),
        source: source.map(Into::into),
    }
}

/// This is a lockfile with one package, whose table holds the given lines after its header.
fn lock_with(lines: &str) -> String {
    format!("version = 4\n\n[[package]]\n{lines}\n")
}

#[test]
fn the_wallet_lockfile_holds_only_allowed_crates() {
    let lock = read("../../Cargo.lock");
    assert_eq!(
        check(&lock, &read("../../allowed-crates.txt")),
        Ok(()),
        "each crate named here needs a line in allowed-crates.txt with its reason, or must leave Cargo.lock"
    );

    assert_eq!(
        unused(&lock, &read("../../allowed-crates.txt")),
        Ok(vec![]),
        "each line named here allows a crate Cargo.lock no longer holds, so the line must go"
    );

    // A parser that found no packages would pass any lockfile, so the wallet's own crate must show.
    let found = packages(&lock).expect("the wallet's lockfile parses");
    assert!(
        found.contains(&package("ofw-lockcheck", "0.1.0", None)),
        "the lockfile read as {found:?}"
    );
}

#[test]
fn a_crate_missing_from_the_list_is_named() {
    let lock = read("tests/fixtures/lock-with-serde.lock");
    assert_eq!(check(&lock, ""), named(&["serde 1.0.228"]));
}

#[test]
fn a_wrong_version_is_named() {
    let lock = read("tests/fixtures/lock-sha1.lock");
    assert_eq!(check(&lock, "sha1 0.10.5"), named(&["sha1 0.10.6"]));
}

#[test]
fn workspace_members_need_no_entry() {
    let lock = read("tests/fixtures/lock-members.lock");
    assert_eq!(check(&lock, ""), Ok(()));
}

#[test]
fn every_crate_missing_from_the_list_is_named() {
    let lock = lock_with(&format!(
        "name = \"a\"\nversion = \"1.0.0\"\nsource = \"{CRATES_IO}\"\n\n\
         [[package]]\nname = \"b\"\nversion = \"2.0.0\"\nsource = \"{CRATES_IO}\""
    ));
    assert_eq!(check(&lock, ""), named(&["a 1.0.0", "b 2.0.0"]));
}

#[test]
fn the_list_takes_comments_reasons_and_blank_lines() {
    let lock = read("tests/fixtures/lock-sha1.lock");
    let allowed = "# Allowed crates\n\nsha1 0.10.6  # SHA-1 for the WebSocket handshake\n";
    assert_eq!(check(&lock, allowed), Ok(()));
}

#[test]
fn a_list_line_without_a_version_is_named() {
    let lock = read("tests/fixtures/lock-members.lock");
    assert_eq!(
        check(&lock, "\nsha1  # the version is missing\n"),
        named(&["allowed-crates.txt line 2 needs a name and a version, and optionally a source"])
    );
}

#[test]
fn a_crate_from_another_source_is_named_with_its_source() {
    // A listed name and version must not let the same crate in from a fork or another registry.
    let lock = lock_with(&format!(
        "name = \"sha1\"\nversion = \"0.10.6\"\nsource = \"{GIT_SHA1}\""
    ));
    let refused = format!("sha1 0.10.6 {GIT_SHA1}");
    assert_eq!(check(&lock, "sha1 0.10.6"), named(&[&refused]));
    assert_eq!(check(&lock, &format!("{refused}  # a pinned fork")), Ok(()));
}

#[test]
fn crates_io_may_be_named_as_a_source() {
    let lock = read("tests/fixtures/lock-sha1.lock");
    assert_eq!(check(&lock, &format!("sha1 0.10.6 {CRATES_IO}")), Ok(()));
}

#[test]
fn a_git_source_is_named_with_its_source() {
    let lock = read("tests/fixtures/lock-git.lock");
    let rev = "ebb5996af7b193a025e74a2ad8549e60f7732b98";
    let source = format!("git+https://github.com/ostermayer/frostsnap?rev={rev}#{rev}");
    let entry = format!("frostsnap_core 0.1.0 {source}");
    assert_eq!(check(&lock, ""), named(&[&entry]));
    assert_eq!(check(&lock, &format!("{entry}  # protocol core")), Ok(()));
}

#[test]
fn a_broken_lockfile_fails_the_check() {
    assert_eq!(
        check(&lock_with("name = \"a\""), ""),
        named(&["Cargo.lock can't be read, because the package at line 3 has no `version`"])
    );
}

#[test]
fn a_patched_crate_is_named_by_its_patch_folder() {
    // A path crate has no source in Cargo.lock, so a patched copy reads like a member there.
    let lock = lock_with("name = \"hpke\"\nversion = \"0.13.0\"");
    let line = "hpke 0.13.0 patches/hpke-0.13.0  # a manifest-only patch";
    assert_eq!(check(&lock, line), Ok(()));
    assert_eq!(unused(&lock, line), Ok(vec![]));
}

#[test]
fn a_patch_line_without_its_crate_is_unused() {
    let published = lock_with(&format!(
        "name = \"hpke\"\nversion = \"0.13.0\"\nsource = \"{CRATES_IO}\""
    ));
    let line = "hpke 0.13.0 patches/hpke-0.13.0";
    assert_eq!(unused(&published, line), Ok(vec![line.to_string()]));
    assert_eq!(check(&published, line), named(&["hpke 0.13.0"]));
    let other_version = lock_with("name = \"hpke\"\nversion = \"0.13.1\"");
    assert_eq!(unused(&other_version, line), Ok(vec![line.to_string()]));
}

#[test]
fn a_patch_line_must_name_the_crates_own_folder() {
    let lock = lock_with("name = \"hpke\"\nversion = \"0.13.0\"");
    let problem = "allowed-crates.txt line 1 must name its patch folder as patches/hpke-0.13.0";
    for line in [
        "hpke 0.13.0 patches/hpke",
        "hpke 0.13.0 patches/../vendor/hpke",
    ] {
        assert_eq!(check(&lock, line), named(&[problem]));
        assert_eq!(unused(&lock, line), Err(vec![problem.to_string()]));
    }
}

#[test]
fn a_line_for_a_crate_the_lockfile_lacks_is_unused() {
    // A stale line would let the crate back in later without a change to the list.
    let lock = read("tests/fixtures/lock-sha1.lock");
    let allowed = format!("serde 1.0.228  # gone\nsha1 0.10.6\nsha1 0.10.6 {GIT_SHA1}\n");
    assert_eq!(
        unused(&lock, &allowed),
        Ok(vec![
            "serde 1.0.228".to_string(),
            format!("sha1 0.10.6 {GIT_SHA1}")
        ])
    );
    assert_eq!(unused(&lock, "sha1 0.10.6"), Ok(vec![]));
}
