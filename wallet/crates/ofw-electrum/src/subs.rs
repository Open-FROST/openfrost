//! This module tracks active Electrum subscriptions and bounded notification queues.

use std::collections::{BTreeSet, VecDeque};

use crate::rpc_frame::RawNotification;
use crate::{ElectrumError, Notification, ScriptHash};

/// Tracks active header and scripthash subscriptions along with queued server pushes.
#[derive(Default)]
pub(crate) struct SubscriptionState {
    headers_subscribed: bool,
    subscribed: BTreeSet<ScriptHash>,
    pending: VecDeque<Notification>,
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

    pub(crate) fn insert_scripthash(&mut self, scripthash: ScriptHash) -> bool {
        self.subscribed.insert(scripthash)
    }

    pub(crate) fn remove_scripthash(&mut self, scripthash: &ScriptHash) {
        self.subscribed.remove(scripthash);
    }

    /// Accepts `raw` only when its channel or scripthash is currently subscribed.
    pub(crate) fn accept(&self, raw: RawNotification) -> Result<Notification, ElectrumError> {
        match raw {
            RawNotification::Header(tip) if self.headers_subscribed => {
                Ok(Notification::Header(tip))
            }
            RawNotification::ScriptHash { scripthash, status }
                if self.subscribed.contains(&scripthash) =>
            {
                Ok(Notification::ScriptHash { scripthash, status })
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

    /// Drops every queued header notification after a failed header subscription rollback.
    pub(crate) fn purge_headers(&mut self) {
        self.pending
            .retain(|notif| !matches!(notif, Notification::Header(_)));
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

    /// Releases all queued notifications and queue capacity on stream poison.
    pub(crate) fn clear_pending(&mut self) {
        self.pending = VecDeque::new();
    }

    fn is_active(&self, notif: &Notification) -> bool {
        match notif {
            Notification::Header(_) => self.headers_subscribed,
            Notification::ScriptHash { scripthash, .. } => self.subscribed.contains(scripthash),
        }
    }
}
