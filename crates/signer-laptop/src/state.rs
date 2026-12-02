//! This module says where the signer's state directory lives, and creates or unlocks the directory.
//! Both take about a second, to derive the key from the device password (Argon2id, 64 MiB), so the
//! window runs them as a [`Job`].

use signer_core::signer::Signer;
use signer_core::storage::{OpenError, StateDir};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

/// This is the state directory's name inside the app's folder.
const STATE: &str = "state";
#[cfg(target_os = "macos")]
const MACOS_APP_FOLDER: &str = "Library/Application Support/org.openfrost.signer";
#[cfg(not(target_os = "macos"))]
const XDG_APP_FOLDER: &str = "openfrost-signer";
#[cfg(not(target_os = "macos"))]
const XDG_DEFAULT_DATA: &str = ".local/share";

/// `Opened` holds the unlocked signer, and anything the user should know about its state
/// directory.
pub struct Opened {
    /// This is the unlocked signer.
    pub signer: Signer,
    /// This is a warning for the home screen, such as a warning that Time Machine may back up the
    /// state directory.
    pub warning: Option<String>,
}

/// `default_dir` says where the signer keeps its state, in the user's local app data.
pub fn default_dir() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    default_dir_from(var("HOME"), var("XDG_DATA_HOME"))
}

/// `default_dir_from` returns `~/Library/Application Support/org.openfrost.signer/state` on macOS.
#[cfg(target_os = "macos")]
pub fn default_dir_from(home: Option<PathBuf>, _xdg_data_home: Option<PathBuf>) -> Option<PathBuf> {
    Some(home?.join(MACOS_APP_FOLDER).join(STATE))
}

/// `default_dir_from` returns `$XDG_DATA_HOME/openfrost-signer/state`. `$XDG_DATA_HOME` is
/// `~/.local/share` unless it is set to an absolute path.
#[cfg(not(target_os = "macos"))]
pub fn default_dir_from(home: Option<PathBuf>, xdg_data_home: Option<PathBuf>) -> Option<PathBuf> {
    let data = match xdg_data_home.filter(|path| path.is_absolute()) {
        Some(data) => data,
        None => home?.join(XDG_DEFAULT_DATA),
    };
    Some(data.join(XDG_APP_FOLDER).join(STATE))
}

/// `resolve` makes `path` absolute, so the file that remembers its port lands beside the state
/// directory, not among its files. A path that ends in `..` has no name of its own, and is refused.
pub fn resolve(path: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(path)
        .map_err(|e| format!("The path {} can't be used ({e}).", path.display()))?;
    match absolute.file_name() {
        Some(_) => Ok(absolute),
        None => Err(format!(
            "Name the state directory itself, not {}.",
            path.display()
        )),
    }
}

/// `create` makes a new signer at `path`, which must not exist yet.
pub fn create(path: &Path, password: &str) -> Result<Opened, String> {
    if path.exists() {
        return Err(format!("There is already a signer at {}.", path.display()));
    }
    let made = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| StateDir::create(path, password));
    let state = made.map_err(|e| format!("Making the signer failed ({e})."))?;
    opened(state)
}

/// `unlock` unlocks the signer at `path`.
pub fn unlock(path: &Path, password: &str) -> Result<Opened, String> {
    let state = StateDir::open(path, password).map_err(|e| match e {
        OpenError::WrongPassword => "That isn't the device password.".into(),
        OpenError::InUse => "This signer is already open in another window.".into(),
        OpenError::Io(e) => format!("Reading the signer's state failed ({e})."),
        corrupt => format!(
            "The signer's state is damaged ({corrupt}). Restore its shares from their backup \
             words onto a new signer."
        ),
    })?;
    opened(state)
}

fn opened(state: StateDir) -> Result<Opened, String> {
    let warning = keep_out_of_backups(state.path()).err();
    let signer = Signer::open(state).map_err(|e| format!("Loading the signer failed ({e})."))?;
    Ok(Opened { signer, warning })
}

/// Restoring a signer's state from a backup can make it sign twice with one nonce, which gives
/// away its share. On macOS the state directory is excluded from Time Machine. Elsewhere the
/// README asks the user to exclude it from their backups.
#[cfg(target_os = "macos")]
fn keep_out_of_backups(path: &Path) -> Result<(), String> {
    exclude_from_time_machine(path).map_err(|e| {
        format!("Time Machine may back up this signer's state ({e}). Exclude it in Time Machine's settings.")
    })
}

/// `exclude_from_time_machine` marks `path` with the extended attribute that `tmutil addexclusion`
/// and `NSURLIsExcludedFromBackupKey` write, which holds the property list string
/// `com.apple.backupd`. The exclusion stays with the
/// directory wherever it moves. `tmutil` itself can take seconds, waiting on the backup daemon.
#[cfg(target_os = "macos")]
fn exclude_from_time_machine(path: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    const NAME: &std::ffi::CStr = c"com.apple.metadata:com_apple_backup_excludeItem";
    /// `com.apple.backupd` as a binary property list.
    const VALUE: &[u8] = b"bplist00_\x10\x11com.apple.backupd\x08\
        \0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x1c";
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: both strings are NUL-terminated, and `VALUE` is valid for `VALUE.len()` bytes.
    let set = unsafe {
        libc::setxattr(
            path.as_ptr(),
            NAME.as_ptr(),
            VALUE.as_ptr().cast(),
            VALUE.len(),
            0,
            0,
        )
    };
    match set {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

#[cfg(not(target_os = "macos"))]
fn keep_out_of_backups(_: &Path) -> Result<(), String> {
    Ok(())
}

/// A `Job` runs work on a thread of its own, so the window keeps drawing.
pub struct Job<T>(Option<JoinHandle<T>>);

impl<T: Send + 'static> Job<T> {
    /// `spawn` starts `work`, and calls `wake` once `work` finishes.
    pub fn spawn(
        work: impl FnOnce() -> T + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> Self {
        Job(Some(std::thread::spawn(move || {
            let result = work();
            wake();
            result
        })))
    }

    /// `take` returns the result, once the work finishes. A job that panicked resumes its panic in
    /// `take`.
    pub fn take(&mut self) -> Option<T> {
        if !self.0.as_ref()?.is_finished() {
            return None;
        }
        let handle = self.0.take()?;
        Some(
            handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        )
    }

    /// `is_running` says whether the job's result hasn't been taken yet.
    pub fn is_running(&self) -> bool {
        self.0.is_some()
    }
}
