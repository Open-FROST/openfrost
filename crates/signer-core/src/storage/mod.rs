//! The state directory holds everything a signer keeps, encrypted at rest under its device
//! password.
//!
//! | File        | Holds                                                    | Sealed |
//! | ----------- | -------------------------------------------------------- | ------ |
//! | `header`    | format version, Argon2id cost, salt, password and board check | no |
//! | `secret`    | the [`DeviceSecret`]                                     | yes    |
//! | `log`       | the [`Record`]s, which are `frostsnap_core` mutations and the name | yes |
//! | `nonce-<n>` | one nonce slot each                                      | yes    |
//!
//! Nothing secret is ever written in plain text, temp files included. A file is sealed in memory,
//! then written to `<name>.tmp`, fsynced and renamed over `<name>`, and then the directory is
//! fsynced.

mod mutation_log;
mod nonce_slot;
mod seal;

pub use mutation_log::Record;
pub use nonce_slot::FileNonceSlot;

use crate::prf::{DeviceSecret, DEVICE_SECRET_LEN};
use mutation_log::MutationLog;
use rand::{CryptoRng, RngCore};
use seal::{Header, Sealer};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const HEADER_FILE: &str = "header";
const SECRET_FILE: &str = "secret";
const TEMP_SUFFIX: &str = ".tmp";
/// This is how many nonce streams the signer keeps. Frostsnap firmware keeps at least 8, and the
/// app asks for 4 per signer.
pub const NONCE_SLOTS: usize = 8;

/// A `Binding` is what a state directory is sealed to besides its device password. On a Raspberry
/// Pi it is the board's serial number, so a card copied into another board won't open in that
/// board. The desktop signer has no binding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Binding(Vec<u8>);

impl Binding {
    /// `none` is the binding to the device password alone.
    pub fn none() -> Self {
        Binding(Vec::new())
    }

    /// `new` makes a binding from `id`, such as a board's serial number.
    pub fn new(id: Vec<u8>) -> Self {
        Binding(id)
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A `StateDir` is a signer's unlocked state directory.
pub struct StateDir {
    sealer: Arc<Sealer>,
    secret: DeviceSecret,
    log: MutationLog,
}

impl StateDir {
    /// `create` makes a new state directory at `path`, which must not exist yet, with a new
    /// random device secret, and so makes a new signer. It is bound to nothing but its device
    /// password.
    pub fn create(path: &Path, password: &str) -> io::Result<Self> {
        Self::create_bound(path, password, &Binding::none())
    }

    /// `create_bound` makes a new state directory, like [`StateDir::create`], that opens only
    /// with `binding`.
    pub fn create_bound(path: &Path, password: &str, binding: &Binding) -> io::Result<Self> {
        Self::create_with_rng(path, password, binding, &mut rand::rngs::OsRng)
    }

    /// `create_with_rng` makes a new state directory like [`StateDir::create_bound`], with its
    /// salt and device secret drawn from `rng`. A test uses it to learn those secrets and check
    /// that none of them reaches the disk in plain text.
    pub fn create_with_rng(
        path: &Path,
        password: &str,
        binding: &Binding,
        rng: &mut (impl RngCore + CryptoRng),
    ) -> io::Result<Self> {
        create_private_dir(path)?;
        // Locked before anything is written, so nothing can erase the directory mid-setup.
        let lock = lock(path).map_err(as_io)?;
        let (header, key) = Header::create(password, binding, rng);
        write_atomic(path, HEADER_FILE, &header.to_bytes())?;
        let sealer = Sealer::new(path, key, lock);
        let secret = DeviceSecret::random(rng);
        sealer.write(SECRET_FILE, secret.as_bytes())?;
        let sealer = Arc::new(sealer);
        let log = MutationLog::create(sealer.clone())?;
        for index in 0..NONCE_SLOTS {
            FileNonceSlot::create(sealer.clone(), index)?;
        }
        Ok(StateDir {
            sealer,
            secret,
            log,
        })
    }

    /// `open` unlocks the state directory at `path`, made by [`StateDir::create`]. Any file that
    /// doesn't open as written makes the whole directory `Corrupt`, so nothing is ever
    /// half-loaded.
    pub fn open(path: &Path, password: &str) -> Result<Self, OpenError> {
        Self::open_bound(path, password, &Binding::none())
    }

    /// `open_bound` unlocks a state directory made with `binding`. A directory made with another
    /// binding is `OtherBoard`.
    pub fn open_bound(path: &Path, password: &str, binding: &Binding) -> Result<Self, OpenError> {
        let lock = lock(path)?;
        let header_bytes = match fs::read(path.join(HEADER_FILE)) {
            Ok(bytes) => bytes,
            // The header is the first file written when a signer is made: a directory without
            // one was cut short before anything else was written.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(OpenError::corrupt(HEADER_FILE))
            }
            Err(e) => return Err(e.into()),
        };
        let header = Header::from_bytes(&header_bytes).ok_or(OpenError::corrupt(HEADER_FILE))?;
        let key = header.unlock(password, binding)?;
        let sealer = Arc::new(Sealer::new(path, key, lock));
        let secret_bytes = sealer.read(SECRET_FILE)?;
        let secret_bytes: [u8; DEVICE_SECRET_LEN] = secret_bytes
            .as_slice()
            .try_into()
            .map_err(|_| OpenError::corrupt(SECRET_FILE))?;
        let log = MutationLog::open(sealer.clone())?;
        Ok(StateDir {
            sealer,
            secret: DeviceSecret::from_bytes(secret_bytes),
            log,
        })
    }

    /// This is the state directory's path.
    pub fn path(&self) -> &Path {
        self.sealer.dir()
    }

    /// This is the device secret sealed in the directory, the source of the signer's keys.
    pub fn device_secret(&self) -> &DeviceSecret {
        &self.secret
    }

    /// `records` returns every record saved so far, oldest first.
    pub fn records(&self) -> &[Record] {
        self.log.records()
    }

    /// `append` saves `records` after the records already saved. On return they are on disk.
    pub fn append(&mut self, records: impl IntoIterator<Item = Record>) -> io::Result<()> {
        self.log.append(records)
    }

    /// `nonce_slots` loads the nonce slots. A signer loads them once, at start, and hands them to
    /// its `FrostSigner`, which is then the only writer of each slot.
    pub fn nonce_slots(&self) -> Result<Vec<FileNonceSlot>, OpenError> {
        (0..NONCE_SLOTS)
            .map(|index| FileNonceSlot::open(self.sealer.clone(), index))
            .collect()
    }

    /// `wipe` erases the signer. It overwrites every file, then removes the directory. Its device
    /// secret goes with it, so its device id can never return.
    pub fn wipe(self) -> io::Result<()> {
        erase_files(self.path())
    }
}

/// `erase_dir` erases the state directory at `path` without unlocking it, for a signer whose
/// device password is lost. It overwrites every file, then removes the directory. It refuses while
/// a signer has the directory open.
pub fn erase_dir(path: &Path) -> io::Result<()> {
    let _lock = lock(path).map_err(as_io)?;
    erase_files(path)
}

fn as_io(e: OpenError) -> io::Error {
    match e {
        OpenError::Io(e) => e,
        other => io::Error::new(io::ErrorKind::ResourceBusy, other.to_string()),
    }
}

/// `lock` takes the directory's lock, held while a signer has it open, so two signers never run on one
/// directory and sign from the same nonces. The lock is on the directory itself, so it doesn't
/// depend on a file inside it that could be missing or replaced.
fn lock(path: &Path) -> Result<File, OpenError> {
    let dir = File::open(path)?;
    match dir.try_lock() {
        Ok(()) => Ok(dir),
        Err(fs::TryLockError::WouldBlock) => Err(OpenError::InUse),
        Err(fs::TryLockError::Error(e)) => Err(OpenError::Io(e)),
    }
}

fn erase_files(path: &Path) -> io::Result<()> {
    // The secret first, so the signer's identity is gone even if the rest is interrupted.
    overwrite_and_remove(&path.join(SECRET_FILE))?;
    for entry in fs::read_dir(path)? {
        overwrite_and_remove(&entry?.path())?;
    }
    fs::remove_dir(path)?;
    sync_dir(parent_dir(path))
}

/// An `OpenError` says why a state directory didn't open.
#[derive(Debug)]
pub enum OpenError {
    /// The device password is wrong.
    WrongPassword,
    /// The directory is bound to another board, because its card was moved or copied.
    OtherBoard,
    /// Another signer has the directory open.
    InUse,
    /// `file` was changed, cut short or replaced since this signer wrote the file.
    Corrupt {
        /// This is the name of the damaged file.
        file: String,
    },
    /// Reading or locking the directory failed.
    Io(io::Error),
}

impl OpenError {
    fn corrupt(file: &str) -> Self {
        OpenError::Corrupt { file: file.into() }
    }
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        OpenError::Io(e)
    }
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            OpenError::WrongPassword => write!(f, "wrong device password"),
            OpenError::OtherBoard => write!(f, "this state directory belongs to another board"),
            OpenError::InUse => write!(f, "another signer has this state directory open"),
            OpenError::Corrupt { file } => write!(f, "the state file {file:?} is damaged"),
            OpenError::Io(e) => write!(f, "couldn't read the state directory: {e}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// `write_atomic` writes `bytes` to `dir/name` so that a crash leaves either the old file or the
/// new file.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let temp: PathBuf = dir.join(format!("{name}{TEMP_SUFFIX}"));
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temp, dir.join(name))?;
    sync_dir(dir)
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

fn create_private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)?;
    sync_dir(parent_dir(path))
}

fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn overwrite_and_remove(path: &Path) -> io::Result<()> {
    let len = match fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.write_all(&vec![0u8; len as usize])?;
    file.sync_all()?;
    fs::remove_file(path)
}
