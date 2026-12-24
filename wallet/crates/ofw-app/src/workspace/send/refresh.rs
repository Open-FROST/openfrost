use super::*;
impl Workspace {
    pub fn adopt_send(&mut self, old: &mut Self, focus: Option<NodeId>) -> bool {
        self.signers.inherit(&old.signers);
        let threshold = self.flow.threshold;
        let balance = self.flow.balance;
        let participants = threshold == old.flow.threshold && self.same_signers(old);
        self.current = Some(Page::Send);
        self.receive.focused = focus;
        std::mem::swap(&mut self.layer, &mut old.layer);
        std::mem::swap(&mut self.flow, &mut old.flow);
        self.flow.threshold = threshold;
        self.flow.balance = balance;
        self.settle_send(Check::Refresh);
        if self.flow.stage == Stage::Coins && self.current_coins() != old.current_coins() {
            self.flow.dirty = true;
            self.keep_focus_outside();
            return self.flow.refresh_coins(&old.coins, &self.coins, focus);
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
                signer.last_health_check.clone_from(&b.last_health_check);
                signer == *b
            })
    }

    fn keep_focus_outside(&mut self) {
        self.flow.preserve_focus = self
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
        self.flow.answer = Some(Answer::Changed);
        let warning = Answer::Changed.warning(None);
        self.receive.announcement = Some(Announcement::assertive(warning.message));
    }

    pub fn carry_drafts(&mut self, old: &mut Self) {
        self.signers.inherit(&old.signers);
        if self.receive.signet && old.receive.signet {
            self.flow.asked = old.flow.asked;
            self.flow.answer = old.flow.answer;
            self.flow.buttons = std::mem::take(&mut old.flow.buttons);
            self.flow.draft = std::mem::take(&mut old.flow.draft);
            self.flow.saved = std::mem::take(&mut old.flow.saved);
        }
    }
    pub fn expired_send(&self) -> bool {
        self.current == Some(Page::Send) && self.flow.dirty
    }
}
