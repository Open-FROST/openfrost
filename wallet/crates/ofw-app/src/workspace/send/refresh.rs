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
        if matches!(self.flow.stage, Stage::Compose | Stage::Review) {
            let changed = self.flow.stage == Stage::Compose
                && self.flow.payment_warning().is_some()
                && self.funding_inputs() != old.funding_inputs();
            self.clear_obsolete_warning(changed);
        }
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

    fn funding_inputs(&self) -> Vec<(&str, u64, bool, bool)> {
        // Valid outpoints are normalized on adoption. Sorting retains duplicate rows.
        let mut inputs: Vec<_> = self
            .coins
            .rows
            .iter()
            .map(|row| {
                let coin = &row.coin;
                (
                    coin.outpoint.as_str(),
                    coin.amount,
                    row.frozen.get(),
                    coin.confirmations > 0,
                )
            })
            .collect();
        inputs.sort_unstable();
        inputs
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
        let reason = "Payment changed. Review it again.";
        self.flow.error = Some(Warning::hint(None, reason));
        self.receive.announcement = Some(Announcement::assertive(reason));
    }
}

impl Workspace {
    pub(super) fn clear_obsolete_warning(&mut self, coins_changed: bool) {
        let f = &mut self.flow;
        let Some(warning) = f.payment_warning() else {
            return;
        };
        let root = self.layer.background_mut();
        if let Some(key) = warning.key {
            let Some(field) = f.corrected(key, &warning.cause, root) else {
                return;
            };
            if f.waiting.is_none() {
                field.set_invalid(false);
                field.set_described_by(None);
            }
        } else {
            match warning.cause {
                Cause::Threshold if f.valid_threshold(self.signers.participants()) => {}
                Cause::Payment(_) if coins_changed || f.funding_changed(root) => {}
                _ => return,
            }
        }
        if f.waiting.is_some() {
            // The command's hint is still visible. Retire only the warning it hid.
            f.previous_error = None;
            f.own = None;
        } else {
            clear_hint(f, root);
        }
    }
}

impl Flow {
    fn payment_warning(&self) -> Option<&Warning> {
        if self.waiting.is_some() {
            self.previous_error.as_ref()
        } else {
            self.error.as_ref()
        }
    }

    fn funding_changed(&self, root: &mut dyn Widget) -> bool {
        self.fields.keys().copied().any(|key| {
            let original = match key {
                Field::Address(i) => self.draft.payees.get(i).map(|p| &p.address),
                Field::Amount(i) => self.draft.payees.get(i).map(|p| &p.amount),
                Field::Rate => Some(&self.draft.rate),
                _ => return false,
            };
            self.input(root, key).map(|f| f.value()) != original.map(String::as_str)
        })
    }

    fn corrected<'a>(
        &self,
        key: Field,
        cause: &Cause,
        root: &'a mut dyn Widget,
    ) -> Option<&'a mut TextField> {
        // A change to the payment link alone can resolve an amount conflict.
        let link = if let Field::Amount(i) = key {
            let address = self.input(root, Field::Address(i))?;
            crate::send::parse(address.value(), i).ok()
        } else {
            None
        };
        let field = self.input(root, key)?;
        let value = field.value();
        let corrected = match key {
            Field::Label => crate::issuance::valid_label(value),
            Field::Address(i) => self.draft.payees.get(i).is_none_or(|p| value != p.address),
            Field::Amount(i) => {
                let current = link
                    .as_ref()
                    .and_then(|uri| self.draft.amount_problem(i, uri, value));
                !matches!(cause, Cause::Payment(p) if current.as_ref() == Some(p))
            }
            Field::Rate => value != self.draft.rate,
            Field::Note(_) => value.is_empty() || crate::issuance::valid_label(value),
        };
        corrected.then_some(field)
    }
}

fn clear_hint(f: &mut Flow, root: &mut dyn Widget) {
    f.error = None;
    f.own = None;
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
