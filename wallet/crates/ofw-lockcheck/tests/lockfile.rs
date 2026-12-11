//! These tests check that `packages` reads every form Cargo writes in a lockfile, apart from a
//! `replace` key, and refuses any other key or layout in a package, because a misread lockfile
//! could hide a crate.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_lockcheck::{check, packages, LockError, Package};

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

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
fn a_format_3_lockfile_reads() {
    let found = packages(&read("tests/fixtures/lock-v3.lock"));
    assert_eq!(
        found,
        Ok(vec![
            package("addr2line", "0.24.2", Some(CRATES_IO)),
            package("adler2", "2.0.1", Some(CRATES_IO)),
            package("webpki-roots", "1.0.2", None),
        ])
    );
}

#[test]
fn packages_keep_their_source() {
    let found = packages(&read("tests/fixtures/lock-sha1.lock"));
    assert_eq!(
        found,
        Ok(vec![
            package("ofw-demo", "0.1.0", None),
            package("sha1", "0.10.6", Some(CRATES_IO)),
        ])
    );
}

#[test]
fn windows_line_endings_read_the_same() {
    let lock = read("tests/fixtures/lock-sha1.lock");
    assert_eq!(packages(&lock.replace('\n', "\r\n")), packages(&lock));
    assert_eq!(
        check(&lock.replace('\n', "\r\n"), ""),
        named(&["sha1 0.10.6"])
    );
}

#[test]
fn unused_patches_hold_no_packages() {
    let lock = format!(
        "version = 4\n\n[[patch.unused]]\nname = \"b\"\nversion = \"2.0.0\"\n\n\
         [[package]]\nname = \"c\"\nversion = \"3.0.0\"\nsource = \"{CRATES_IO}\"\n\
         checksum = \"00\"\n"
    );
    assert_eq!(
        packages(&lock),
        Ok(vec![package("c", "3.0.0", Some(CRATES_IO))])
    );
}

#[test]
fn a_replaced_package_is_an_error() {
    // A [replace] builds other code under a listed crate's name and version, a member's included.
    let lock = lock_with(&format!(
        "name = \"c\"\nversion = \"3.0.0\"\nsource = \"{CRATES_IO}\"\nreplace = \"c 3.0.0\""
    ));
    assert_eq!(packages(&lock), Err(LockError::Replaced { line: 7 }));
    assert!(check(&lock, "c 3.0.0  # listed").is_err());
}

#[test]
fn old_metadata_holds_no_packages() {
    // Lockfiles from before format version 3 kept checksums in a `[metadata]` table.
    let lock = format!(
        "[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n\n[metadata]\n\
         \"checksum b 2.0.0 ({CRATES_IO})\" = \"00\"\n\n\
         [[package]]\nname = \"b\"\nversion = \"2.0.0\"\nsource = \"{CRATES_IO}\"\n"
    );
    assert_eq!(
        packages(&lock),
        Ok(vec![
            package("a", "1.0.0", None),
            package("b", "2.0.0", Some(CRATES_IO)),
        ])
    );
}

#[test]
fn an_indented_header_still_starts_a_package() {
    let lock = "  [[package]]\nname = \"a\"\nversion = \"1.0.0\"\nsource = \"git+x\"\n";
    assert_eq!(
        packages(lock),
        Ok(vec![package("a", "1.0.0", Some("git+x"))])
    );
}

#[test]
fn a_package_without_a_version_is_an_error() {
    assert_eq!(
        packages(&lock_with("name = \"a\"")),
        Err(LockError::MissingField {
            line: 3,
            field: "version"
        })
    );
}

#[test]
fn a_field_set_twice_is_an_error() {
    let lock = lock_with("name = \"a\"\nname = \"b\"\nversion = \"1.0.0\"");
    assert_eq!(
        packages(&lock),
        Err(LockError::DuplicateField {
            line: 5,
            field: "name"
        })
    );
}

#[test]
fn a_value_cargo_never_writes_is_an_error() {
    for value in [r#""a\"b""#, r#""a\\b""#, "\"\"", "a", "\"a", "{ x = 1 }"] {
        let lock = lock_with(&format!("name = {value}\nversion = \"1.0.0\""));
        assert_eq!(
            packages(&lock),
            Err(LockError::BadLine { line: 4 }),
            "{value}"
        );
    }
}

#[test]
fn a_key_cargo_never_writes_is_an_error() {
    // Each of the first five lines sets `source` for TOML, so skipping the line would make the
    // crate look like a workspace member.
    for key_line in [
        "  source = \"git+x\"",
        "\tsource = \"git+x\"",
        "\"source\" = \"git+x\"",
        " \"source\" = \"git+x\",",
        "source  = \"git+x\"",
        "source=\"git+x\"",
        "checksum = 42",
        "dependencies = \"x\"",
        "dependencies = []",
        "features = \"x\"",
        "# a comment",
    ] {
        let lock = lock_with(&format!("name = \"a\"\nversion = \"1.0.0\"\n{key_line}"));
        assert_eq!(
            packages(&lock),
            Err(LockError::BadLine { line: 6 }),
            "{key_line}"
        );
    }
}

#[test]
fn a_multi_line_string_cannot_hide_a_source() {
    // TOML reads the header as part of the string, so the source belongs to the package.
    let lock = lock_with(
        "name = \"a\"\nversion = \"1.0.0\"\nignored = \"\"\"\n[[patch.unused]]\n\"\"\"\n\
         source = \"git+https://example.com/a\"",
    );
    assert_eq!(packages(&lock), Err(LockError::BadLine { line: 6 }));
    assert!(check(&lock, "").is_err());
}

#[test]
fn an_array_holds_only_items_and_closes() {
    let item = "name = \"a\"\nversion = \"1.0.0\"\ndependencies = [\n";
    for (lines, line) in [
        ("source = \"git+x\"\n]", 7),
        ("  \"b\",\n]", 7),
        (" \"b\"\n]", 7),
        (" \"b\",", 6),
    ] {
        let lock = lock_with(&format!("{item}{lines}"));
        assert_eq!(packages(&lock), Err(LockError::BadLine { line }), "{lines}");
    }
}

#[test]
fn a_table_cargo_never_writes_is_an_error() {
    for header in [
        "[[ package ]]",
        "[[package]] # a comment",
        "[package]",
        "[root]",
    ] {
        let lock = format!("version = 4\n{header}\nname = \"a\"\nversion = \"1.0.0\"\n");
        assert_eq!(
            packages(&lock),
            Err(LockError::UnknownTable { line: 2 }),
            "{header}"
        );
    }
}

#[test]
fn a_package_outside_a_table_is_an_error() {
    let lock = "version = 4\npackage = [{ name = \"a\", version = \"1.0.0\" }]\n";
    assert_eq!(packages(lock), Err(LockError::BadLine { line: 2 }));
}
