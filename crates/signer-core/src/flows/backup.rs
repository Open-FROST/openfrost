//! These are the backup flows. They show a share's backup, check it, and restore a share from
//! a backup.

use super::{debug, misc, Action, Flows, Prompt};
use crate::summary;
use crate::ui::{BackupWords, SignerUi};
use frostsnap_comms::CommsMisc;
use frostsnap_core::device::restoration::{
    BackupDisplayPhase, ConsolidatePhase, EnterBackupPhase, ToUserRestoration,
};
use rand::rngs::OsRng;
use std::io;

impl<U: SignerUi> Flows<U> {
    pub(super) fn restoration(
        &mut self,
        restoration: ToUserRestoration,
    ) -> io::Result<Vec<Action>> {
        match restoration {
            ToUserRestoration::DisplayBackup { phase, .. } => {
                self.show(Prompt::RevealBackup(Box::new(phase)))
            }
            ToUserRestoration::CheckBackup { phase, .. } => {
                self.show(Prompt::CheckBackup(Box::new(phase)))
            }
            ToUserRestoration::EnterBackup { phase } => self.show(Prompt::EnterBackup(phase)),
            ToUserRestoration::BackupSaved {
                share_image,
                key_name,
                threshold,
                ..
            } => {
                let named = self.save_pending_name()?;
                let restored = summary::restored(share_image, key_name, threshold);
                self.ui.backup_saved(&restored);
                return Ok(named);
            }
            // Confirmed without asking, like Frostsnap firmware: the user has nothing to check.
            ToUserRestoration::ConsolidateBackup(phase) => return self.consolidate(phase),
        }
        Ok(vec![])
    }

    fn consolidate(&mut self, phase: ConsolidatePhase) -> io::Result<Vec<Action>> {
        let (core, mut prf) = self.signer.core_and_prf();
        let sends: Vec<_> = core
            .finish_consolidation(&mut prf, phase, &mut OsRng)
            .into_iter()
            .collect();
        let mut actions = self.device_sends(sends)?;
        actions.extend(self.save_pending_name()?);
        Ok(actions)
    }

    /// The words are decrypted only now, after the user asks to see the backup.
    pub(super) fn reveal_backup(&mut self, phase: &BackupDisplayPhase) -> io::Result<Vec<Action>> {
        match phase.decrypt_to_backup(&mut self.signer.prf()) {
            Ok(backup) => {
                self.ui.show_backup(&backup);
                self.show(Prompt::BackupShown);
                Ok(vec![])
            }
            Err(e) => self.done(vec![debug(e)]),
        }
    }

    pub(super) fn check_backup(
        &mut self,
        phase: &BackupDisplayPhase,
        entered: BackupWords,
    ) -> io::Result<Vec<Action>> {
        let ours = match phase.decrypt_to_backup(&mut self.signer.prf()) {
            Ok(ours) => ours,
            Err(e) => return self.done(vec![debug(e)]),
        };
        let matches = ours == entered;
        self.ui.backup_checked(matches);
        let checked = CommsMisc::BackupChecked {
            access_structure_ref: phase.access_structure_ref,
            share_index: phase.share_index,
        };
        Ok(matches.then(|| misc(checked)).into_iter().collect())
    }

    pub(super) fn enter_backup(
        &mut self,
        phase: EnterBackupPhase,
        words: BackupWords,
    ) -> io::Result<Vec<Action>> {
        let core = self.signer.core();
        let sends: Vec<_> = core
            .tell_coordinator_about_backup_load_result(phase, words)
            .into_iter()
            .collect();
        let actions = self.device_sends(sends)?;
        self.done(actions)
    }
}
