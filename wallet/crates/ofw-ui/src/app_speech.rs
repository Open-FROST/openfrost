//! Live announcements across normal and recovery publishes.
use super::*;
use crate::app_a11y_gate::can_deliver_to;

/// The first publish sets the baseline. Remember covered updates as well so
/// dismissing a dialog never replays background progress.
pub(super) struct LiveSpeech {
    last: std::collections::BTreeMap<NodeId, crate::Announcement>,
    // A recovery publish has no effect drain. Keep only the latest visible
    // change for each live region until the host can receive it.
    pending: std::collections::BTreeMap<NodeId, crate::Announcement>,
}

impl LiveSpeech {
    pub(super) fn new(records: &crate::access_record::Records) -> Self {
        Self {
            last: records.speech.clone(),
            pending: std::collections::BTreeMap::new(),
        }
    }
}

impl App {
    pub(super) fn collect_live_speech(
        &mut self,
        next: &A11ySnapshot,
        events: &mut Vec<crate::A11yEvent>,
    ) {
        let speech = &mut self.speech;
        speech.pending.retain(|id, message| {
            self.build.records.speech.get(id) == Some(message) && can_deliver_to(next, *id)
        });
        for (&id, message) in &self.build.records.speech {
            if speech.last.get(&id) != Some(message)
                && self.snapshot.node(id).is_some()
                && can_deliver_to(next, id)
            {
                let _ = speech.pending.insert(id, message.clone());
                events.push(crate::A11yEvent::Announcement(message.clone()));
            }
        }
        speech.last.clone_from(&self.build.records.speech);
    }

    pub(super) fn drain_live_speech(&mut self, effects: &mut Vec<AppEffect>) {
        let pending = std::mem::take(&mut self.speech.pending);
        effects.extend(pending.into_values().map(AppEffect::Announce));
    }
}
