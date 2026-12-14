//! This module tracks active Electrum subscriptions and bounded notification queues.

use std::collections::{BTreeSet, VecDeque};

use crate::rpc_frame::RawNotification;
use crate::{ElectrumError, Notification, ScriptHash};

/// Tracks an in-flight first-time subscription awaiting the server's initial ACK reply.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PendingSubscription {
    #[default]
    None,
    Headers,
    ScriptHash(ScriptHash),
}

/// Result of classifying a server push against active and pending subscriptions.
pub(crate) enum AcceptOutcome {
    /// The channel is active and the notification should be queued or returned.
    Queued(Notification),
    /// The notification arrived for a pending first-time subscription before its initial ACK.
    IgnoredPremature,
}

/// Tracks active header and scripthash subscriptions along with queued server pushes.
#[derive(Default)]
pub(crate) struct SubscriptionState {
    headers_subscribed: bool,
    subscribed: BTreeSet<ScriptHash>,
    pending: VecDeque<Notification>,
    pending_sub: PendingSubscription,
}

impl SubscriptionState {
    pub(crate) fn headers_subscribed(&self) -> bool {
        self.headers_subscribed
    }

    pub(crate) fn set_headers_subscribed(&mut self, active: bool) {
        self.headers_subscribed = active;
    }

    pub(crate) fn subscribed_len(&self) -> usize {
        self.subscribed.len()
    }

    pub(crate) fn queued_len(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn contains_scripthash(&self, scripthash: &ScriptHash) -> bool {
        self.subscribed.contains(scripthash)
    }

    pub(crate) fn insert_scripthash(&mut self, scripthash: ScriptHash) -> bool {
        self.subscribed.insert(scripthash)
    }

    pub(crate) fn remove_scripthash(&mut self, scripthash: &ScriptHash) {
        self.subscribed.remove(scripthash);
    }

    pub(crate) fn set_pending_sub(&mut self, pending: PendingSubscription) {
        self.pending_sub = pending;
    }

    pub(crate) fn clear_pending_sub(&mut self) {
        self.pending_sub = PendingSubscription::None;
    }

    /// Classifies `raw` against active channels and any pending first-time subscription.
    pub(crate) fn accept(&self, raw: RawNotification) -> Result<AcceptOutcome, ElectrumError> {
        match raw {
            RawNotification::Header(tip) if self.headers_subscribed => {
                Ok(AcceptOutcome::Queued(Notification::Header(tip)))
            }
            RawNotification::Header(_) if self.pending_sub == PendingSubscription::Headers => {
                Ok(AcceptOutcome::IgnoredPremature)
            }
            RawNotification::ScriptHash { scripthash, status }
                if self.subscribed.contains(&scripthash) =>
            {
                Ok(AcceptOutcome::Queued(Notification::ScriptHash {
                    scripthash,
                    status,
                }))
            }
            RawNotification::ScriptHash { scripthash, .. }
                if self.pending_sub == PendingSubscription::ScriptHash(scripthash) =>
            {
                Ok(AcceptOutcome::IgnoredPremature)
            }
            _ => Err(ElectrumError::UnsolicitedSubscription),
        }
    }

    /// Enqueues `notif` when queue size stays below `max_queued`.
    pub(crate) fn push_bounded(
        &mut self,
        notif: Notification,
        max_queued: usize,
    ) -> Result<(), ElectrumError> {
        if self.pending.len() >= max_queued {
            return Err(ElectrumError::TooManyNotifications);
        }
        self.pending.push_back(notif);
        Ok(())
    }

    /// Pops the next queued notification that still belongs to an active subscription.
    pub(crate) fn pop_active(&mut self) -> Option<Notification> {
        while let Some(notif) = self.pending.pop_front() {
            if self.is_active(&notif) {
                return Some(notif);
            }
        }
        None
    }

    /// Drains all queued notifications that still belong to active subscriptions.
    pub(crate) fn drain_active(&mut self) -> Vec<Notification> {
        let mut out = Vec::new();
        while let Some(notif) = self.pop_active() {
            out.push(notif);
        }
        out
    }

    /// Drops every queued notification belonging to `target`.
    pub(crate) fn purge_scripthash(&mut self, target: &ScriptHash) {
        self.pending.retain(|notif| {
            !matches!(
                notif,
                Notification::ScriptHash { scripthash, .. } if scripthash == target
            )
        });
    }

    /// Releases all active subscriptions, pending flags and queued notifications on poison.
    pub(crate) fn clear_all(&mut self) {
        self.headers_subscribed = false;
        self.subscribed.clear();
        self.pending = VecDeque::new();
        self.pending_sub = PendingSubscription::None;
    }

    fn is_active(&self, notif: &Notification) -> bool {
        match notif {
            Notification::Header(_) => self.headers_subscribed,
            Notification::ScriptHash { scripthash, .. } => self.subscribed.contains(scripthash),
        }
    }
}
