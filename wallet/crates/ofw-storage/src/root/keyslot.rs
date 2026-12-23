//! The [`ofw_keyslot::Root`] side of the hardened root: every keyring and state call that
//! `ofw-keyslot` makes runs through the locked directory descriptor.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::ErrorKind;

use ofw_keyslot::{IoError, Root, MAX_KEYRING_LEN, STATE_DIR_PREFIX};

use super::{map_io, HardenedRoot};
use crate::fs_atomic::{
    erase_state_dir_at, list_state_names, read_capped_with_file, rename, sync, write_temp_and_sync,
};
use crate::fs_open::{check_regular_single_link, is_umask_error, open_file_read_hardened};
use crate::fs_unix::unlink_at;
use crate::layout::{is_hex_state_dir, KEYRING_FILE, KEYRING_TEMP_FILE};

fn is_safe_state_name(name: &str) -> bool {
    name.starts_with(STATE_DIR_PREFIX) && !name.contains(['/', '\\', '\0'])
}

impl HardenedRoot {
    /// Reads `keyring` and keeps its descriptor so erase can sync the exact bytes it parsed.
    pub(crate) fn read_keyring_with_file(&self) -> Result<Option<(File, Vec<u8>)>, IoError> {
        self.verify_root_identity("read_keyring")?;
        read_capped_with_file(&self.path.join(KEYRING_FILE), MAX_KEYRING_LEN + 1)
            .map_err(|kind| IoError::new("read_keyring", kind))
    }
}

impl Root for HardenedRoot {
    fn read_keyring(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        self.read_keyring_with_file()
            .map(|read| read.map(|(_, bytes)| bytes))
    }

    fn write_temp(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        self.verify_root_identity("write_temp")?;
        let temp = self.path.join(KEYRING_TEMP_FILE);
        self.delete_temp()
            .map_err(|e| IoError::new("write_temp", e.kind()))?;
        if let Err(err) = write_temp_and_sync(&temp, bytes) {
            let _ = unlink_at(&self.dir_fd, KEYRING_TEMP_FILE, false);
            self.umask_refused |= is_umask_error(&err);
            return Err(map_io("write_temp", err));
        }
        sync(&self.dir_fd).map_err(|e| map_io("write_temp", e))
    }

    fn replace_keyring(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("replace_keyring")?;
        let (target, temp) = (
            self.path.join(KEYRING_FILE),
            self.path.join(KEYRING_TEMP_FILE),
        );
        check_regular_single_link(&target).map_err(|e| map_io("replace_keyring", e))?;
        if check_regular_single_link(&temp)
            .map_err(|e| map_io("replace_keyring", e))?
            .is_none()
        {
            return Err(IoError::new("replace_keyring", ErrorKind::NotFound));
        }
        rename(&temp, &target).map_err(|e| map_io("replace_keyring", e))
    }

    fn sync_root(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("sync_root")?;
        sync(&self.dir_fd).map_err(|e| map_io("sync_root", e))
    }

    fn sync_keyring(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("sync_keyring")?;
        let file = open_file_read_hardened(&self.path.join(KEYRING_FILE))
            .map_err(|e| map_io("sync_keyring", e))?;
        sync(&file).map_err(|e| map_io("sync_keyring", e))
    }

    fn delete_temp(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("delete_temp")?;
        unlink_at(&self.dir_fd, KEYRING_TEMP_FILE, false).map_err(|e| map_io("delete_temp", e))
    }

    fn states(&mut self) -> Result<Vec<String>, IoError> {
        self.verify_root_identity("states")?;
        crate::fault::point("readdir.states").map_err(|e| map_io("states", e))?;
        list_state_names(&self.path, is_safe_state_name).map_err(|e| map_io("states", e))
    }

    fn erase_state(&mut self, name: &str) -> Result<(), IoError> {
        self.verify_root_identity("erase_state")?;
        if self.preserve_generations {
            return Err(IoError::new("erase_state", ErrorKind::PermissionDenied));
        }
        if !is_hex_state_dir(name) {
            return Err(IoError::new("erase_state", ErrorKind::InvalidInput));
        }
        erase_state_dir_at(&self.dir_fd, name).map_err(|e| map_io("erase_state", e))
    }

    fn set_session(&mut self, session: u64) {
        self.session = session;
    }

    fn session(&self) -> u64 {
        self.session
    }
}
