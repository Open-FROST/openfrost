use super::*;
impl Workspace {
    pub fn adopt_send(&mut self, old: &mut Self, focus: Option<NodeId>) -> bool {
        self.signers.inherit(&old.signers);
        let threshold = self.flow.threshold;
        let balance = self.flow.balance;
        let participants = threshold == old.flow.threshold && self.same_signers(old);
        let changed_coins =
            old.flow.stage == Stage::Coins && self.current_coins() != old.current_coins();
        self.current = Some(Page::Send);
        self.receive.focused = focus;
        std::mem::swap(&mut self.layer, &mut old.layer);
        std::mem::swap(&mut self.flow, &mut old.flow);
        self.flow.threshold = threshold;
        self.flow.balance = balance;
        if changed_coins {
            self.flow.dirty = true;
            self.keep_focus_outside();
        } else if !participants
            && matches!(self.flow.stage, Stage::Pick | Stage::Signing | Stage::Ready)
        {
            self.invalidate_review();
        } else {
            self.check_send();
        }
        !self.flow.dirty
    }

    fn same_signers(&self, old: &Self) -> bool {
        let before = &old.signers.signers;
        let after = &self.signers.signers;
        // Presence changes update the status dots. A different device,
        // transport or backup warning requires a new decision.
        self.signers.consistent
            && old.signers.consistent
            && before.len() == after.len()
            && before.iter().zip(after).all(|(a, b)| {
                let mut signer = a.clone();
                signer.state = b.state;
                signer == *b
            })
    }

    fn keep_focus_outside(&mut self) {
        self.flow.keep_landmark = self
            .receive
            .focused
            .is_some_and(|id| !stops(self.layer.background()).contains(&id));
    }

    pub(super) fn invalidate_review(&mut self) {
        self.keep_focus_outside();
        let _ = self.flow.read(self.layer.background_mut());
        if self.flow.signed.is_empty() {
            self.flow.edit();
        } else {
            self.flow.reset();
        }
        self.flow.dirty = true;
        let reason = "Payment changed. Review it again.";
        self.flow.error = Some((None, reason.into()));
        self.receive.announcement = Some(Announcement::assertive(reason));
    }
}

impl Workspace {
    pub(super) fn clear_send_error(&mut self) {
        let f = &mut self.flow;

        let Some((Some(key), _)) = &f.error else {
            return;
        };
        let root = self.layer.background_mut();
        let Some(field) = f
            .fields
            .get(key)
            .and_then(|id| crate::receive::find::<TextField>(root, *id))
        else {
            return;
        };
        let value = field.value();
        let changed = match *key {
            Field::Label => crate::issuance::valid_label(value),
            Field::Address(i) => f.draft.payees.get(i).is_none_or(|p| value != p.address),
            Field::Amount(i) => f.draft.payees.get(i).is_none_or(|p| value != p.amount),
            Field::Rate => value != f.draft.rate,
            Field::Note(_) => value.is_empty() || crate::issuance::valid_label(value),
        };
        if f.waiting.is_some() || field.has_preedit() || !changed {
            return;
        }
        field.set_invalid(false);
        field.set_described_by(None);
        clear_hint(f, root);
    }
}
pub(super) fn clear_hint(f: &mut Flow, root: &mut dyn Widget) {
    f.error = None;
    if let Some(hint) = f
        .hint
        .and_then(|id| crate::receive::find::<Label>(root, id))
    {
        hint.set_text("");
    }
    if let Some(button) = f
        .fresh_button
        .and_then(|id| crate::receive::find::<Button>(root, id))
    {
        button.set_disabled(true);
    }
}

impl Workspace {
    pub fn carry_drafts(&mut self, old: &mut Self) {
        self.signers.inherit(&old.signers);
        if self.receive.signet && old.receive.signet {
            self.flow.draft = std::mem::take(&mut old.flow.draft);
            self.flow.saved = std::mem::take(&mut old.flow.saved);
        }
    }
    pub fn expired_send(&self) -> bool {
        self.current == Some(Page::Send) && self.flow.dirty
    }
}
