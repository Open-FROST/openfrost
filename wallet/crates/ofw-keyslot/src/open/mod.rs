//! This module opens a slot from platform factors and verifies the keyring and slot set.

mod factors;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_floor;
#[cfg(test)]
mod tests_helpers;
#[cfg(test)]
mod tests_open_cleanup;
#[cfg(test)]
mod tests_prechecks;
#[cfg(test)]
mod tests_reauth;
mod types;

pub use types::{Inputs, MissingFloor, OpenError};

use factors::{
    check_disk_keyring, check_floor, check_slot_factors, collect_binding, collect_factor_outputs,
    find_slot,
};
#[cfg(test)]
use tests_helpers::{record_open_drops, record_reauth_drops};
#[cfg(test)]
pub(crate) use tests_helpers::{take_open_drop_hooks, take_reauth_drop_hooks};

use crate::cleanup::CleanupError;
use crate::derive::{derive_slot_keypair, slot_seed, slot_transcript, SlotKeyPair, TRANSCRIPT_LEN};
use crate::format::{Keyring, Platform, SlotRecord};
use crate::hardware::binding::BindingKey;
use crate::keys::{BindingAnswer, MasterKey, SlotId};
use crate::platform::Env;
use crate::slot_set::{open_slot_set, OpenedSlotSet};
use crate::store::{FloorCheckError, Fresh, Store};
use crate::wrap::{open_wrap, WrapMode};

impl Store {
    /// Opens `slot` in `keyring` using `env` and `inputs`, following design 24's unlock order.
    ///
    /// On the desktop with a floor backend, and always on the Mac signer, this method reads the
    /// floor before any factor. [`MissingFloor::Accept`] requires user confirmation. Before
    /// prompting any factor or querying the phone binding key, it validates the slot's inputs and
    /// compares `<root>/keyring` byte for byte against `keyring`, refusing with
    /// [`OpenError::KeyringChanged`] on mismatch and [`OpenError::Io`] on a read error. Right after
    /// the slot opens and before post-unlock cleanup, this method records a new session number with
    /// [`crate::Root::set_session`], making the returned handle the only live session on
    /// `env.root`. Cleanup then syncs `keyring` and root, removes obsolete state directories and
    /// keys, and raises the desktop floor. Safety failures (`Locked`, `KeyringChanged`,
    /// `BelowFloor`, `Sync`, `Floor` or a keyring read error) drop the store and return an error,
    /// while housekeeping failures in listing or deletion still raise the floor and return the
    /// store with [`Store::cleanup_issue`] populated. The new session stays recorded after a
    /// cleanup failure, so every older handle stays superseded.
    pub fn open(
        env: &mut Env<'_>,
        keyring: &Keyring,
        slot: SlotId,
        inputs: &Inputs<'_>,
        missing: MissingFloor,
    ) -> Result<(Store, Fresh), OpenError> {
        check_floor(env, keyring.header(), missing)?;
        let record = find_slot(keyring, slot)?;
        check_slot_factors(env, keyring.header().platform, record, inputs)?;
        check_disk_keyring(env, keyring)?;
        let unpinned = BindingKey::unpinned(keyring.header().binding_id);
        let (mut store, fresh) = Self::open_checked_slot(env, keyring, record, inputs, unpinned)?;
        store.set_session(Store::begin_session(env));
        #[cfg(test)]
        record_open_drops(&mut store);
        if let Err(err) = finish_open_cleanup(&mut store, env) {
            drop(store);
            return Err(err);
        }
        Ok((store, fresh))
    }

    /// Re-opens `slot` of this store's keyring with fresh factors and returns only a [`Fresh`]
    /// proof without keeping a second unlocked store or beginning a new root session.
    ///
    /// This method checks the root session number before any read or factor call, locking the
    /// handle and returning [`OpenError::Locked`] on a mismatch. It then checks the desktop
    /// version floor (when `env.floor` is `Some`) and verifies that `<root>/keyring` still
    /// matches this session's keyring, locking the store on any refusal or read error. It skips
    /// post-unlock cleanup, compares the recovered master key against this store's master key in
    /// constant time, and drops every secret opened before returning. A locked store refuses with
    /// [`OpenError::Locked`].
    pub fn reauthenticate(
        &mut self,
        env: &mut Env<'_>,
        slot: SlotId,
        inputs: &Inputs<'_>,
    ) -> Result<Fresh, OpenError> {
        if self.is_locked() {
            return Err(OpenError::Locked);
        }
        if !self.matches_session(env) {
            self.lock();
            return Err(OpenError::Locked);
        }
        self.require_floor_and_disk_for_reauth(env)?;
        #[cfg_attr(not(test), allow(unused_mut))]
        let (mut opened, fresh) =
            Self::open_without_floor(env, self.keyring(), slot, inputs, self.binding_key())?;
        #[cfg(test)]
        record_reauth_drops(&mut opened);
        let matches = bool::from(opened.master_key().ct_eq(self.master_key()));
        drop(opened);
        if !matches {
            return Err(OpenError::WrapFailed);
        }
        Ok(fresh)
    }

    fn require_floor_and_disk_for_reauth(&mut self, env: &mut Env<'_>) -> Result<(), OpenError> {
        match self.check_desktop_floor(env) {
            Ok(()) => {}
            Err(FloorCheckError::Unreadable(err)) => {
                self.lock();
                return Err(OpenError::FloorUnreadable(err));
            }
            Err(FloorCheckError::BelowFloor) => {
                self.lock();
                return Err(OpenError::BelowFloor);
            }
        }
        match self.matches_disk(env) {
            Ok(true) => Ok(()),
            Ok(false) => {
                self.lock();
                Err(OpenError::KeyringChanged)
            }
            Err(err) => {
                self.lock();
                Err(OpenError::Io(err))
            }
        }
    }

    /// Opens `slot` with the binding key `binding`, checking only its factors and adapters.
    pub(crate) fn open_without_floor(
        env: &mut Env<'_>,
        keyring: &Keyring,
        slot: SlotId,
        inputs: &Inputs<'_>,
        binding: BindingKey,
    ) -> Result<(Store, Fresh), OpenError> {
        let record = find_slot(keyring, slot)?;
        check_slot_factors(env, keyring.header().platform, record, inputs)?;
        Self::open_checked_slot(env, keyring, record, inputs, binding)
    }

    fn open_checked_slot(
        env: &mut Env<'_>,
        keyring: &Keyring,
        record: &SlotRecord,
        inputs: &Inputs<'_>,
        mut binding: BindingKey,
    ) -> Result<(Store, Fresh), OpenError> {
        let header = keyring.header();
        let transcript = slot_transcript(&header.static_bytes(), &record.description());
        let outputs = collect_factor_outputs(env, keyring, record, inputs)?;
        let seed = slot_seed(&transcript, &outputs);
        drop(outputs);
        let keypair = derive_slot_keypair(&seed);
        drop(seed);
        let answer = collect_binding(env, keyring, record.id, &mut binding)?;
        let (mk, slot_set) = open_with_keypair(keyring, record, &transcript, keypair, answer)?;
        let store = Store::from_opened(keyring.clone(), slot_set, mk, binding);
        Ok((store, Fresh::new(header.store_id, header.generation)))
    }
}

fn is_housekeeping_error(err: CleanupError) -> bool {
    matches!(
        err,
        CleanupError::Io(_)
            | CleanupError::Keystore(_)
            | CleanupError::StateStillPresent
            | CleanupError::AliasStillPresent
            | CleanupError::PendingRecord
    )
}

fn finish_open_cleanup(store: &mut Store, env: &mut Env<'_>) -> Result<(), OpenError> {
    match store.cleanup(env) {
        Ok(()) => {
            store.set_cleanup_issue(None);
            Ok(())
        }
        Err(err) if is_housekeeping_error(err) && !store.is_locked() => {
            store.set_cleanup_issue(Some(err));
            Ok(())
        }
        Err(CleanupError::Io(err)) => Err(OpenError::Io(err)),
        Err(err) => Err(OpenError::Cleanup(err)),
    }
}

fn wrap_mode_for_open<'a>(
    header: &crate::format::Header,
    slot: SlotId,
    binding: Option<&'a BindingAnswer>,
) -> Result<WrapMode<'a>, OpenError> {
    match (header.platform, binding) {
        (platform, Some(binding)) if platform.is_signer() => Ok(WrapMode::Bound {
            binding,
            binding_id: header.binding_id,
            slot_id: slot,
        }),
        (Platform::Desktop, None) => Ok(WrapMode::Desktop),
        _ => Err(OpenError::WrapFailed),
    }
}

/// Opens `slot` directly from precomputed factor outputs and optional phone binding answer.
#[cfg(test)]
pub(crate) fn open_with_outputs(
    keyring: &Keyring,
    slot: SlotId,
    outputs: &[crate::keys::FactorOutput],
    binding: Option<&BindingAnswer>,
) -> Result<(Store, Fresh), OpenError> {
    let record = find_slot(keyring, slot)?;
    if outputs.len() != record.entries.len() {
        return Err(OpenError::WrapFailed);
    }
    let header = keyring.header();
    let transcript = slot_transcript(&header.static_bytes(), &record.description());
    let seed = slot_seed(&transcript, outputs);
    let keypair = derive_slot_keypair(&seed);
    drop(seed);
    let binding_copy = binding.map(|src| {
        let mut copy = BindingAnswer::zeroed();
        copy.as_mut_bytes().copy_from_slice(src.bytes());
        copy
    });
    let (mk, slot_set) = open_with_keypair(keyring, record, &transcript, keypair, binding_copy)?;
    let unpinned = BindingKey::unpinned(header.binding_id);
    let store = Store::from_opened(keyring.clone(), slot_set, mk, unpinned);
    Ok((store, Fresh::new(header.store_id, header.generation)))
}

#[inline(always)]
fn open_with_keypair(
    keyring: &Keyring,
    record: &SlotRecord,
    transcript: &[u8; TRANSCRIPT_LEN],
    keypair: SlotKeyPair,
    binding: Option<BindingAnswer>,
) -> Result<(MasterKey, OpenedSlotSet), OpenError> {
    let SlotKeyPair { sk, pk } = keypair;
    let header = keyring.header();
    let mk = open_wrap_dropping_secrets(header, record, transcript, sk, binding)?;
    let slot_set =
        open_slot_set(keyring, &mk, Some((record.id, &pk))).map_err(OpenError::SlotSet)?;
    Ok((mk, slot_set))
}

#[inline(always)]
fn open_wrap_dropping_secrets(
    header: &crate::format::Header,
    record: &SlotRecord,
    transcript: &[u8; TRANSCRIPT_LEN],
    sk: crate::derive::KemPrivateKey,
    binding: Option<BindingAnswer>,
) -> Result<MasterKey, OpenError> {
    let mode = wrap_mode_for_open(header, record.id, binding.as_ref())?;
    let header_bytes = header.bytes();
    let mk = open_wrap(
        mode,
        &sk,
        &header.sender_pk,
        &header_bytes,
        transcript,
        &record.enc,
        &record.ct,
    )
    .map_err(|_| OpenError::WrapFailed)?;
    drop(sk);
    drop(binding);
    Ok(mk)
}
