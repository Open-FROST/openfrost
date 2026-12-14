//! This crate checks the wallet's `Cargo.lock` against `allowed-crates.txt`.
//!
//! The wallet takes no crate from outside the repository unless `allowed-crates.txt` names the
//! crate at its exact version and source (decision 25 in `doc/decisions.md`). [`check`] names
//! every crate in a lockfile that the list doesn't allow, and [`unused`] names every line of the
//! list that matches no crate in the lockfile. Workspace members have no `source` in
//! the lockfile and need no entry. Other path dependencies have no source either, so `check.sh`
//! also checks that every crate with a path is a workspace member or a patched copy of a published
//! crate. A patched copy lives at `patches/<name>-<version>`, and its line names that folder as
//! its source.
//!
//! [`packages`] reads only the subset of TOML that Cargo writes in a lockfile. A misread lockfile
//! could hide a crate, so any other table, key or value is an error.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod lock;

use std::collections::BTreeSet;

pub use lock::{packages, LockError, Package};

/// This is the source `Cargo.lock` gives every crate from crates.io.
const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// This folder, relative to the wallet, holds the patched copies of published crates.
const PATCHES: &str = "patches/";

/// `check` checks a lockfile against an allowed list, and names every crate the list doesn't
/// allow.
///
/// The list holds one `name version` per line, for a crate from crates.io. A crate from any other
/// source adds the source as `Cargo.lock` writes it, as `name version source`. A word that starts
/// with `#` starts a comment, which is where each line's reason goes, and blank lines are ignored.
/// A crate the list doesn't allow is named in the same form. A lockfile or a list that can't be
/// read fails the check too, with the reason in place of a crate.
pub fn check(lock: &str, allowed: &str) -> Result<(), Vec<String>> {
    let allowed: BTreeSet<String> = allowed_crates(allowed)?.into_iter().collect();
    let refused: Vec<String> = sourced_crates(lock)?
        .into_iter()
        .filter(|entry| !allowed.contains(entry))
        .collect();
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused)
    }
}

/// `unused` names every entry in the allowed list that matches no crate in the lockfile, in the
/// list's order.
///
/// A stale entry would let its crate back in later without a change to the list, so the list
/// should hold only crates the lockfile holds. A patch entry, `name version patches/name-version`,
/// matches a crate of that name and version without a source. A lockfile or a list that can't be
/// read gives its reason in the error, like [`check`].
pub fn unused(lock: &str, allowed: &str) -> Result<Vec<String>, Vec<String>> {
    let mut found: BTreeSet<String> = sourced_crates(lock)?.into_iter().collect();
    found.extend(patch_entries(lock)?);
    let allowed = allowed_crates(allowed)?;
    Ok(allowed
        .into_iter()
        .filter(|entry| !found.contains(entry))
        .collect())
}

/// This gives the entry of every crate in a lockfile that has a source, in the lockfile's order.
fn sourced_crates(lock: &str) -> Result<Vec<String>, Vec<String>> {
    let found = packages(lock)
        .map_err(|error| vec![format!("Cargo.lock can't be read, because {error}")])?;
    Ok(found
        .iter()
        .filter_map(|package| {
            let source = package.source.as_deref()?;
            Some(entry(&package.name, &package.version, source))
        })
        .collect())
}

/// This gives the patch entry that each crate without a source would have, in the lockfile's
/// order. A workspace member gets one too, because a lockfile can't tell a member from a patch.
/// `check.sh` refuses a member whose name doesn't start with `ofw-`, so no member can keep a
/// patch line in use.
fn patch_entries(lock: &str) -> Result<Vec<String>, Vec<String>> {
    let found = packages(lock)
        .map_err(|error| vec![format!("Cargo.lock can't be read, because {error}")])?;
    Ok(found
        .iter()
        .filter(|package| package.source.is_none())
        .map(|package| {
            let folder = patch_folder(&package.name, &package.version);
            entry(&package.name, &package.version, &folder)
        })
        .collect())
}

/// This gives the folder that must hold the patched copy of a crate.
fn patch_folder(name: &str, version: &str) -> String {
    format!("{PATCHES}{name}-{version}")
}

/// This gives a crate's entry, in the form the list and the check's answer both use. The source
/// is left out for crates.io, so most lines stay short.
fn entry(name: &str, version: &str, source: &str) -> String {
    if source == CRATES_IO {
        format!("{name} {version}")
    } else {
        format!("{name} {version} {source}")
    }
}

/// This reads the allowed list into its entries, in the list's order.
fn allowed_crates(list: &str) -> Result<Vec<String>, Vec<String>> {
    let mut allowed = Vec::new();
    let mut problems = Vec::new();
    for (index, text) in list.lines().enumerate() {
        // A git source holds a `#` inside a word, so a comment starts only at a word's start.
        let words: Vec<&str> = text
            .split_whitespace()
            .take_while(|word| !word.starts_with('#'))
            .collect();
        match words.as_slice() {
            [] => {}
            [name, version] => {
                allowed.push(entry(name, version, CRATES_IO));
            }
            [name, version, source]
                if source.starts_with(PATCHES) && *source != patch_folder(name, version) =>
            {
                problems.push(format!(
                    "allowed-crates.txt line {} must name its patch folder as {}",
                    index + 1,
                    patch_folder(name, version)
                ));
            }
            [name, version, source] => {
                allowed.push(entry(name, version, source));
            }
            _ => problems.push(format!(
                "allowed-crates.txt line {} needs a name and a version, and optionally a source",
                index + 1
            )),
        }
    }
    if problems.is_empty() {
        Ok(allowed)
    } else {
        Err(problems)
    }
}
