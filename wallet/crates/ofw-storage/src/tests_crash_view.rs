//! How the crash harness looks at a run's directory, also at entries that lost owner bits.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Adds every file under `dir` to `files`.
pub(crate) fn collect_files(dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for path in listing(dir) {
        match fs::symlink_metadata(&path).unwrap().is_dir() {
            true => collect_files(&path, files),
            false => {
                let bytes = with_owner_bits(&path, OWNER_READ, || fs::read(&path).unwrap());
                files.insert(path, bytes);
            }
        }
    }
}

/// The owner bits that a listing needs, and the bit that a read needs.
pub(crate) const OWNER_LIST: u32 = 0o500;
const OWNER_READ: u32 = 0o400;

/// Lists the paths in `dir`.
pub(crate) fn listing(dir: &Path) -> Vec<PathBuf> {
    let read = || {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect()
    };
    with_owner_bits(dir, OWNER_LIST, read)
}

/// Runs `look` with the owner bits `bits` added to `path` for the call. A restrictive umask
/// leaves entries that the owner may not read, and the harness still looks inside.
pub(crate) fn with_owner_bits<T>(path: &Path, bits: u32, look: impl FnOnce() -> T) -> T {
    let mode = fs::symlink_metadata(path).unwrap().mode() & 0o7777;
    if mode & bits == bits {
        return look();
    }
    fs::set_permissions(path, fs::Permissions::from_mode(mode | bits)).unwrap();
    let seen = look();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    seen
}
