//! Core can extend either active descriptor between listing and import.

use super::{inconsistent, Calls, CoreBackend, CoreSession, SyncError};
use ofw_core_rpc::{ChainInfo, CoreRpcError, ImportDescriptor, ImportTimestamp, ListedDescriptor};
use ofw_wallet::{KeychainKind, VerifiedTx, WalletDescriptor, WalletState};
use std::collections::BTreeSet;

const BRANCHES: [KeychainKind; 2] = [KeychainKind::External, KeychainKind::Internal];

pub(crate) fn required_end<'a>(
    wallet: &'a WalletState,
    fresh: impl IntoIterator<Item = &'a VerifiedTx>,
) -> Result<u32, SyncError> {
    let mut probe = wallet.derivation().clone();
    let stored = wallet.txs().values().map(|t| t.verified());
    let scripts: BTreeSet<_> = stored
        .chain(fresh)
        .flat_map(|tx| &tx.transaction().output)
        .map(|out| out.script_pubkey.as_script())
        .collect();
    // A newly visible output can expose an older, preserved transaction in either branch.
    let mut todo: Vec<_> = scripts
        .iter()
        .filter_map(|s| probe.locate_script(s))
        .collect();
    while let Some((branch, index)) = todo.pop() {
        for loc in probe.mark_used(branch, index)? {
            if scripts.contains(probe.all_derived_scripts()[&loc].as_script()) {
                todo.push(loc);
            }
        }
    }
    Ok(BRANCHES
        .map(|b| probe.derived_count(b))
        .into_iter()
        .max()
        .unwrap_or(1)
        - 1)
}

fn descriptors(wallet: &WalletState, end: u32) -> Vec<ImportDescriptor> {
    let descriptor = wallet.derivation().descriptor();
    let ranged = descriptor.is_ranged();
    BRANCHES
        .into_iter()
        .filter_map(|branch| {
            Some(ImportDescriptor {
                desc: descriptor.to_keychain_string(branch)?,
                active: ranged,
                internal: ranged.then_some(branch == KeychainKind::Internal),
                range: ranged.then_some((0, end)),
                next_index: None,
                timestamp: ImportTimestamp::Now,
                label: None,
            })
        })
        .collect()
}

// A shared end must cover the largest installed range, including the next unused index.
fn reconcile(
    requests: &mut [ImportDescriptor],
    listed: &[ListedDescriptor],
    mut end: u32,
) -> (u32, bool) {
    for request in requests.iter_mut() {
        if let Some(known) = listed.iter().find(|d| d.desc == request.desc) {
            if let Some((_, high)) = known.range {
                end = end.max(high).max(known.next_index.unwrap_or_default());
                request.next_index = known.next_index;
            }
        }
    }
    for request in requests.iter_mut().filter(|r| r.active) {
        request.range = Some((0, end));
    }
    let covered = requests.iter().all(|req| {
        listed.iter().any(|d| {
            d.desc == req.desc
                && d.range == req.range
                && d.active == req.active
                && d.internal == req.internal
        })
    });
    (end, covered)
}

impl CoreSession {
    fn covers(
        &self,
        start: u64,
        need: u32,
        entries: &[ImportDescriptor],
        listed: &[ListedDescriptor],
    ) -> bool {
        if self.pending_rescan_from.is_some()
            || self.pruned_horizon.is_some_and(|floor| start < floor)
            || self.imported_range_end.is_none_or(|end| end < need)
        {
            return false;
        }
        entries.iter().all(|req| {
            listed.iter().any(|d| {
                d.desc == req.desc
                    && d.active == req.active
                    && d.internal == req.internal
                    && match (req.range, d.range) {
                        (None, None) => true,
                        (Some((0, end)), Some((0, installed))) => installed >= end,
                        _ => false,
                    }
            })
        })
    }

    fn plan_rescan(&mut self, birthday: u64, start: u64) {
        // A deeper scan can supersede a warning left by a failed wallet save.
        self.pending_clamped_from = (start > birthday).then_some(birthday);
        self.pruned_horizon = (start > birthday).then_some(start);
        self.pending_rescan_from = Some(start);
    }
}

impl<B: CoreBackend> Calls<'_, B> {
    /// A node below the birthday has no block to scan from there yet, so scan only its tip.
    pub(crate) fn prepare(
        &mut self,
        s: &mut CoreSession,
        w: &WalletState,
        chain: &ChainInfo,
        need: u32,
    ) -> Result<(), SyncError> {
        self.ensure(s)?;
        let birthday = w.birthday_height().min(chain.blocks);
        let start = birthday.max(chain.prune_height.unwrap_or_default());
        let mut end = need.max(s.imported_range_end.unwrap_or_default());
        loop {
            let mut entries = descriptors(w, end);
            let listed = self.installed(w)?;
            if s.covers(start, need, &entries, &listed) {
                return Ok(());
            }
            s.plan_rescan(birthday, start);
            let covered;
            (end, covered) = reconcile(&mut entries, &listed, end);
            let result = self.cover(&entries, covered, chain, birthday, start);
            if covered || !self.widen(&result) {
                result?;
                break;
            }
        }
        s.imported_range_end = Some(end);
        s.pending_rescan_from = (birthday < w.birthday_height()).then_some(start);
        Ok(())
    }

    fn installed(&mut self, w: &WalletState) -> Result<Vec<ListedDescriptor>, SyncError> {
        let name = self.name.clone();
        let mut listed = self.call(|b| b.list_descriptors(&name))?;
        // Core can spell hardened origins with h while the wallet emits apostrophes.
        for d in &mut listed {
            if let Ok(desc) = WalletDescriptor::parse(&d.desc, w.network()) {
                d.desc = desc.to_canonical_string();
            }
        }
        Ok(listed)
    }

    fn ensure(&mut self, s: &mut CoreSession) -> Result<(), SyncError> {
        let name = self.name.clone();
        if !s.wallet_ready {
            self.call(|b| b.ensure_watch_wallet(&name))?;
            s.wallet_ready = true;
        }
        Ok(())
    }

    fn cover(
        &mut self,
        entries: &[ImportDescriptor],
        covered: bool,
        chain: &ChainInfo,
        birthday: u64,
        start: u64,
    ) -> Result<(), SyncError> {
        let name = self.name.clone();
        // A fresh process cannot tell whether a prior import finished rescanning.
        if covered {
            let stop = self.call(|b| b.rescan_blockchain_to_tip(&name, start, chain.blocks))?;
            if stop < chain.blocks {
                return Err(inconsistent());
            }
        } else {
            let scan =
                self.call(|b| b.import_descriptors_and_rescan(&name, entries, birthday, chain))?;
            if scan.start_height != start || scan.stop_height < chain.blocks {
                return Err(inconsistent());
            }
        }
        Ok(())
    }

    fn widen(&mut self, result: &Result<(), SyncError>) -> bool {
        if self.left.max_widening_retries == 0
            || !matches!(
                result,
                Err(SyncError::BackendFailed(CoreRpcError::Rpc { .. })
                    | SyncError::PartialImport(_))
            )
        {
            return false;
        }
        self.left.max_widening_retries -= 1;
        true
    }
}
