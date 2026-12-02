//! This module holds the signer's state, which is `frostsnap_core`'s `FrostSigner` and the
//! signer's name, loaded from and saved to its state directory.

use crate::prf::{device_keypair, DeviceSecret};
use crate::storage::{FileNonceSlot, OpenError, Record, StateDir};
use frostsnap_comms::DeviceName;
use frostsnap_core::device::FrostSigner;
use frostsnap_core::device_nonces::AbSlots;
use frostsnap_core::DeviceId;
use std::io;

/// A `Signer` is `frostsnap_core`'s `FrostSigner`, together with its state directory and its
/// saved name.
pub struct Signer {
    core: FrostSigner<FileNonceSlot>,
    state: StateDir,
    name: Option<DeviceName>,
}

impl Signer {
    /// `open` builds the signer from its state directory. It derives the keypair from the device
    /// secret, then replays every saved record in order, as Frostsnap firmware replays its flash
    /// log.
    pub fn open(state: StateDir) -> Result<Self, OpenError> {
        let keypair = device_keypair(state.device_secret());
        let mut core = FrostSigner::new(keypair, AbSlots::new(state.nonce_slots()?));
        let mut name = None;
        for record in state.records() {
            match record {
                Record::Core(mutation) => {
                    core.apply_mutation(mutation.clone());
                }
                Record::Name(saved) => name = Some(DeviceName::truncate(saved.clone())),
            }
        }
        Ok(Signer { core, state, name })
    }

    /// This is the signer's device id, the public key of its device keypair.
    pub fn device_id(&self) -> DeviceId {
        self.core.device_id()
    }

    /// This is the name the signer has saved, if it has saved a name.
    pub fn name(&self) -> Option<&DeviceName> {
        self.name.as_ref()
    }

    pub(crate) fn core(&mut self) -> &mut FrostSigner<FileNonceSlot> {
        &mut self.core
    }

    /// `prf` returns the device PRF, which `frostsnap_core` uses to derive share keys and nonces.
    pub(crate) fn prf(&self) -> &DeviceSecret {
        self.state.device_secret()
    }

    /// `core_and_prf` returns both the core and the PRF, for the core calls that need the two at
    /// once.
    pub(crate) fn core_and_prf(&mut self) -> (&mut FrostSigner<FileNonceSlot>, &DeviceSecret) {
        (&mut self.core, self.state.device_secret())
    }

    /// `save` writes the core's staged mutations to disk. The flows call it before they send
    /// anything that depends on those mutations.
    pub(crate) fn save(&mut self) -> io::Result<()> {
        let staged: Vec<_> = self.core.staged_mutations().drain(..).collect();
        self.state.append(staged.into_iter().map(Record::Core))
    }

    pub(crate) fn save_name(&mut self, name: DeviceName) -> io::Result<()> {
        self.state.append([Record::Name(name.to_string())])?;
        self.name = Some(name);
        Ok(())
    }

    /// `erase` erases the signer's state directory, and with it the device secret that produces its
    /// id.
    pub fn erase(self) -> io::Result<()> {
        self.state.wipe()
    }
}
