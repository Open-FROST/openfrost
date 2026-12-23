//! This module defines the store handle, fresh-unlock proof and session checks.

use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering};

pub use crate::start::{start, PendingRecordState, Start, StartError};

use crate::cleanup::CleanupError;
use crate::derive::derive_state_key;
use crate::format::{Keyring, Platform};
use crate::hardware::binding::BindingKey;
use crate::keys::{BindingId, MasterKey, SlotId, StateKey, StoreId};
use crate::platform::{Env, FloorError, IoError};
use crate::slot_set::OpenedSlotSet;

/// The next store session number. One counter for the whole process keeps every number unique,
/// even when a caller opens a second `Root` for the same directory, and zero stays "no session".
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

/// This token proves that a slot of this store was opened with fresh factors for a change.
///
/// `Fresh` is neither `Clone` nor `Copy`, so each user-initiated change consumes one unlock proof.
#[derive(Debug)]
pub struct Fresh {
    store_id: StoreId,
    generation: u64,
}

impl Fresh {
    pub(crate) fn new(store_id: StoreId, generation: u64) -> Self {
        Self {
            store_id,
            generation,
        }
    }

    pub(crate) fn matches(&self, store: &Store) -> bool {
        self.store_id == store.store_id() && self.generation == store.generation()
    }
}

/// This error reports that [`Store::state_key`] was called after the store session locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locked;

impl fmt::Display for Locked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the store session is locked")
    }
}

impl std::error::Error for Locked {}

/// Internal error when re-checking the desktop version floor before a destructive step.
pub(crate) enum FloorCheckError {
    Unreadable(FloorError),
    BelowFloor,
}

struct StoreSecrets {
    slot_set: OpenedSlotSet,
    master_key: MasterKey,
}

/// This handle holds an unlocked store's verified keyring, slot set and master key.
pub struct Store {
    keyring: Keyring,
    binding: BindingKey,
    secrets: Option<StoreSecrets>,
    cleanup_issue: Option<CleanupError>,
    session: u64,
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Store(..)")
    }
}

impl Store {
    pub(crate) fn from_opened(
        keyring: Keyring,
        slot_set: OpenedSlotSet,
        master_key: MasterKey,
        binding: BindingKey,
    ) -> Self {
        Self {
            keyring,
            binding,
            secrets: Some(StoreSecrets {
                slot_set,
                master_key,
            }),
            cleanup_issue: None,
            session: 0,
        }
    }

    pub(crate) fn set_session(&mut self, session: u64) {
        self.session = session;
    }

    /// Starts a new session on `env.root` and returns its number, so every older handle on the
    /// root refuses its next call.
    pub(crate) fn begin_session(env: &mut Env<'_>) -> u64 {
        let session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        env.root.set_session(session);
        session
    }

    pub(crate) fn matches_session(&self, env: &Env<'_>) -> bool {
        self.session != 0 && self.session == env.root.session()
    }

    #[cfg(test)]
    pub(crate) fn session_id(&self) -> u64 {
        self.session
    }

    /// Returns the housekeeping failure left over from post-unlock cleanup, if any.
    ///
    /// A listing or deletion failure in cleanup doesn't deny the store, and the
    /// next unlock retries cleanup. A later re-key whose step 7 sweeps and verifies every leftover
    /// clears the failure. An add sweeps no state or phone key, so the failure stays after an add.
    pub fn cleanup_issue(&self) -> Option<CleanupError> {
        self.cleanup_issue
    }

    pub(crate) fn set_cleanup_issue(&mut self, issue: Option<CleanupError>) {
        self.cleanup_issue = issue;
    }

    /// Returns whether this store session has locked and dropped its secrets.
    ///
    /// A handle that a newer [`Store::open`] or [`Store::create`] superseded learns of it only at
    /// its next call that takes the environment, such as [`Store::state_key`]. Until then this
    /// method returns `false` for it, so a lock screen must not rely on this method alone.
    pub fn is_locked(&self) -> bool {
        self.secrets.is_none()
    }

    /// Derives the 32-byte state key for sealing this store's state directory.
    ///
    /// A handle that a newer [`Store::open`] or [`Store::create`] on `env.root` superseded locks
    /// here, so its secrets wipe, and refuses with [`Locked`].
    pub fn state_key(&mut self, env: &Env<'_>) -> Result<StateKey, Locked> {
        if !self.matches_session(env) {
            self.lock();
        }
        let secrets = self.secrets.as_ref().ok_or(Locked)?;
        Ok(derive_state_key(self.store_id(), &secrets.master_key))
    }

    /// Derives the state key without the session check, for tests that hold no environment.
    #[cfg(test)]
    pub(crate) fn current_state_key(&self) -> Result<StateKey, Locked> {
        let secrets = self.secrets.as_ref().ok_or(Locked)?;
        Ok(derive_state_key(self.store_id(), &secrets.master_key))
    }

    /// Returns the authenticated keyring.
    pub fn keyring(&self) -> &Keyring {
        &self.keyring
    }

    /// Returns the store's target platform.
    pub fn platform(&self) -> Platform {
        self.keyring.header().platform
    }

    /// Returns the store identifier.
    pub fn store_id(&self) -> StoreId {
        self.keyring.header().store_id
    }

    /// Returns the keyring's current generation.
    pub fn generation(&self) -> u64 {
        self.keyring.header().generation
    }

    /// Returns the active state directory generation.
    pub fn state_gen(&self) -> u64 {
        self.keyring.header().state_gen
    }

    /// Returns the current binding identifier (all zero on desktop).
    pub fn binding_id(&self) -> BindingId {
        self.keyring.header().binding_id
    }

    /// The binding key that made or opened this keyring.
    pub(crate) fn binding_key(&self) -> BindingKey {
        self.binding
    }

    /// Returns the slot identifiers in canonical keyring order.
    pub fn slot_ids(&self) -> Vec<SlotId> {
        self.keyring.slots().iter().map(|slot| slot.id).collect()
    }

    /// Drops the master key and opened slot set at once so every secret wipes on drop.
    pub(crate) fn lock(&mut self) {
        self.secrets = None;
    }

    pub(crate) fn master_key(&self) -> &MasterKey {
        &self.secrets.as_ref().expect("unlocked store").master_key
    }

    pub(crate) fn slot_set(&self) -> &OpenedSlotSet {
        &self.secrets.as_ref().expect("unlocked store").slot_set
    }

    /// Says whether the keyring on disk is byte for byte the keyring this session opened.
    ///
    /// After an uncertain commit or an external file replacement, disk holds a different keyring.
    /// Changes and cleanup check this condition at entry and again immediately before committing
    /// or deleting, and lock the session when disk differs.
    pub(crate) fn matches_disk(&self, env: &mut Env<'_>) -> Result<bool, IoError> {
        let on_disk = env.root.read_keyring()?;
        Ok(on_disk.is_some_and(|bytes| bytes == self.keyring.to_bytes()))
    }

    /// Reads the desktop or Mac signer version floor, refusing an unreadable floor, one above this
    /// store's generation, or a Mac signer without a floor backend.
    pub(crate) fn check_desktop_floor(&self, env: &mut Env<'_>) -> Result<(), FloorCheckError> {
        let backend = env.floor_for(self.platform());
        let Some(floor) = backend.map_err(FloorCheckError::Unreadable)? else {
            return Ok(());
        };
        match floor
            .read(&self.store_id())
            .map_err(FloorCheckError::Unreadable)?
        {
            Some(seen) if seen > self.generation() => Err(FloorCheckError::BelowFloor),
            Some(_) | None => Ok(()),
        }
    }

    pub(crate) fn replace_state(
        &mut self,
        keyring: Keyring,
        slot_set: OpenedSlotSet,
        rekeyed: Option<(MasterKey, BindingKey)>,
    ) {
        self.keyring = keyring;
        let mut master_key = self.secrets.take().expect("unlocked store").master_key;
        if let Some((new_key, binding)) = rekeyed {
            master_key = new_key;
            self.binding = binding;
        }
        self.secrets = Some(StoreSecrets {
            slot_set,
            master_key,
        });
        #[cfg(test)]
        crate::change::tests_post_commit::observe(self);
    }

    pub(crate) fn into_slot_set(self) -> OpenedSlotSet {
        self.secrets.expect("unlocked store").slot_set
    }

    #[cfg(test)]
    pub(crate) fn record_secret_drops(&mut self) -> Vec<ofw_secret::DropHook> {
        let secrets = self.secrets.as_mut().expect("unlocked store");
        let mut hooks = vec![
            secrets.master_key.record_on_drop(),
            secrets.slot_set.sender_sk.record_on_drop(),
        ];
        for slot in &mut secrets.slot_set.slots {
            hooks.push(slot.recipient_pk.record_on_drop());
        }
        hooks
    }

    #[cfg(test)]
    pub(crate) fn replace_keyring_for_test(&mut self, keyring: Keyring) {
        self.keyring = keyring;
    }
}
