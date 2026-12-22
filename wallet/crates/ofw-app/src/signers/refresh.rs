use super::{Card, Directory};
use crate::Signer;
use ofw_ui::NodeId;

impl Directory {
    // A visit owns live controls. Once it ends, a stale press must not
    // address a new visit while the bridge still holds the old ids.
    pub fn leave(&mut self) {
        let consistent = self.consistent;
        let confirmed = std::mem::take(&mut self.confirmed);
        *self = Self::new(std::mem::take(&mut self.signers));
        self.confirmed = confirmed;
        self.consistent = consistent;
    }

    pub fn refreshed(&self, mut signers: Vec<Signer>) -> Self {
        let consistent = super::filter_roster(&mut signers);
        let cards = signers
            .iter()
            .map(|s| {
                let card = self.cards.get(&s.slot).copied().unwrap_or_else(Card::new);
                (s.slot, card)
            })
            .collect();
        let keep_actions = !self.signers.is_empty() && !signers.is_empty();
        let retain = |id| if keep_actions { id } else { NodeId::next() };
        let mut next = Self {
            confirmed: Default::default(),
            cards,
            consistent,
            signers,
            add: self.add,
            health: retain(self.health),
            address: retain(self.address),
            pending: self.pending.clone(),
        };
        next.inherit(self);
        next
    }

    fn contains(&self, id: NodeId) -> bool {
        self.add == id
            || (!self.signers.is_empty() && (self.address == id || self.health == id))
            || self.cards.values().any(|c| c.details == id)
    }

    pub fn fallback(&self, next: &Self, target: Option<NodeId>) -> Option<NodeId> {
        let id = target?;
        (self.contains(id) && !next.contains(id)).then_some(next.add)
    }

    pub fn keeps_dialog(&self, next: &Self, opener: NodeId) -> bool {
        if !next.contains(opener) {
            return false;
        }
        let Some((&slot, _)) = self.cards.iter().find(|(_, card)| card.details == opener) else {
            return true;
        };
        self.signers
            .iter()
            .find(|s| s.slot == slot)
            .zip(next.signers.iter().find(|s| s.slot == slot))
            .is_some_and(|(old, new)| same_details(old, new))
    }
}

// Presence changes only the tile and the status bar.
fn same_details(old: &Signer, new: &Signer) -> bool {
    old.device_id == new.device_id
        && old.name == new.name
        && old.manufacturer == new.manufacturer
        && old.model == new.model
        && old.kind == new.kind
        && old.badge == new.badge
        && old.last_health_check == new.last_health_check
        && old.backup == new.backup
}

impl Directory {
    pub fn inherit(&mut self, old: &Self) {
        use crate::BackupStatus::{Confirmed, PossibleRollback, Unconfirmed};
        self.confirmed.clone_from(&old.confirmed);
        for signer in &old.signers {
            if matches!(signer.backup, Confirmed | PossibleRollback) {
                self.confirmed.insert(signer.device_id);
            }
        }
        for signer in &mut self.signers {
            if signer.backup == Unconfirmed && self.confirmed.contains(&signer.device_id) {
                signer.backup = PossibleRollback;
            }
        }
    }
}
