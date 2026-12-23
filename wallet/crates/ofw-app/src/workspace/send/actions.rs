use super::*;

impl Workspace {
    pub(in crate::workspace) fn send_command(&mut self) {
        self.clear_obsolete_warning(false);
        let Some(action) = self.flow.submission(self.layer.background_mut()) else {
            self.announce_send_error();
            return;
        };
        self.flow.error = None;
        let own = self.flow.own.take();
        self.flow.dirty = true;
        self.flow.next.set(None);
        match action {
            Act::Review => self.fund(),
            Act::Pick(index) => self.pick(index),
            Act::Unfreeze(index) => self.unfreeze(index),
            Act::Fresh(i) => {
                if !own.is_some_and(|(index, old)| {
                    index == i && self.flow.draft.still_refused(i, &old.0, &self.receive.book)
                }) {
                    return;
                }
                let coins = self.current_coins();
                if let Err(problem) = self.flow.draft.fresh(i, &mut self.receive.book, &coins) {
                    self.flow.refuse(problem);
                }
            }
            Act::Broadcast => self.post(),
            other => self.flow.apply(other, self.signers.participants()),
        }
        self.receive.announcement = self.flow.speech(action);
    }

    fn announce_send_error(&mut self) {
        if self.flow.dirty && !self.flow.refused {
            if let Some(warning) = &self.flow.error {
                self.receive.announcement = Some(Announcement::assertive(warning.message));
            }
        }
    }
    fn unfreeze(&mut self, i: usize) {
        if let Some(row) = self
            .coins
            .rows
            .get(i)
            .filter(|row| self.flow.selected(&row.coin))
        {
            row.frozen.set(false);
            self.flow.controls = None;
            self.flow.picked = Some(i);
        }
    }
    fn pick(&mut self, i: usize) {
        let Some(coin) = self.coins.rows.get(i) else {
            return;
        };
        let picks = self.flow.draft.picks.get_or_insert_with(BTreeSet::new);
        if !picks.remove(&coin.coin.outpoint) {
            coin.frozen.set(false);
            picks.insert(coin.coin.outpoint.clone());
        }
        self.flow.controls = None;
        self.flow.picked = Some(i);
    }

    fn fund(&mut self) {
        let coins = self.current_coins();
        let f = &mut self.flow;
        match f.draft.review(&mut self.receive.book, &coins, &f.saved) {
            Ok(plan) => {
                f.stage = if plan.reuse() {
                    Stage::Warning
                } else {
                    Stage::Review
                };
                f.plan = Some(plan);
            }
            Err(problem) => f.refuse(problem),
        }
    }

    pub(in crate::workspace) fn current_coins(&self) -> Vec<Coin> {
        #[cfg(test)]
        warning::CHECKS.set(warning::CHECKS.get() + 1);
        self.coins
            .rows
            .iter()
            .map(|c| Coin {
                frozen: c.frozen.get(),
                ..c.coin.clone()
            })
            .collect()
    }
}

impl Flow {
    fn apply(&mut self, action: Act, signers: &[crate::Signer]) {
        match action {
            Act::Example => self.first_recipient(true),
            Act::Add => self.add_recipient(),
            Act::Remove(i) => self.remove_recipient(i),
            Act::Max => self.first_recipient(false),
            Act::Coins => self.stage = Stage::Coins,
            Act::Auto => {
                self.draft.picks = None;
                self.edit();
            }
            Act::Edit => self.edit(),
            Act::Cancel => self.reset(),
            Act::Continue => self.stage = Stage::Review,
            Act::Save => self.save(),
            Act::Resume(i) => self.resume(i),
            Act::Choose => self.validate(signers),
            Act::Toggle(slot) => self.toggle(slot),
            Act::Start => self.start(),
            Act::Details => self.detail = !self.detail,
            Act::Sign(slot) => self.sign(slot),
            _ => {}
        }
    }

    fn first_recipient(&mut self, example: bool) {
        let Some(payee) = self.draft.payees.first_mut() else {
            return;
        };
        if example {
            *payee = Payee::new(EXAMPLE, EXAMPLE_SATS);
        } else {
            ofw_ui::wipe_string(&mut payee.amount);
            payee.amount = "max".into();
        }
    }
    fn save(&mut self) {
        self.saved.push(std::mem::take(&mut self.draft));
        self.reset();
    }
    fn resume(&mut self, i: usize) {
        let draft = self.saved.remove(i);
        if self.draft.has_content() {
            self.save();
        } else {
            self.reset();
        }
        self.draft = draft;
    }
    fn speech(&self, action: Act) -> Option<Announcement> {
        if let Some(warning) = &self.error {
            return Some(Announcement::assertive(warning.message));
        }
        let text = match action {
            Act::Sign(slot) if self.stage == Stage::Ready => {
                format!("Signer {slot} signed in the demo. Ready to broadcast.")
            }
            Act::Sign(slot) => format!("Signer {slot} signed in the demo."),
            Act::Start => NOTICE.into(),
            Act::Broadcast => "Demo only. Nothing was broadcast.".into(),
            Act::Review if self.stage == Stage::Warning => {
                return Some(Announcement::assertive("Recipient address reused."))
            }
            Act::Fresh(_) => "New address reserved.".into(),
            _ => return None,
        };
        Some(Announcement::polite(text))
    }

    pub(super) fn refuse(&mut self, p: Problem) {
        if let Problem::Own(i) = p {
            self.own = self
                .draft
                .payees
                .get(i)
                .map(|p| (i, crate::send::PaymentText(p.address.clone())));
        }
        let (key, message) = Self::describe_problem(&p);
        self.error = Some(Warning {
            key,
            message,
            cause: Cause::Payment(p),
        });
    }
    fn describe_problem(p: &Problem) -> (Option<Field>, &'static str) {
        use ofw_select::Error;
        match *p {
            Problem::Own(i) => (
                Some(Field::Address(i)),
                "This wallet address is unavailable.",
            ),
            Problem::Amount(i) => (Some(Field::Amount(i)), "Check the amount and payment link."),
            Problem::Address(i) => (
                Some(Field::Address(i)),
                "Enter a valid signet address or link.",
            ),
            Problem::PrivateKeyRefused => (None, crate::REFUSED),
            Problem::Exhausted => (None, "No fresh demo addresses remain."),
            Problem::Coin => (None, "Pick available coins first."),
            Problem::Label => (Some(Field::Label), "Enter a label (1 to 80 characters)."),
            Problem::Select(Error::InvalidFeeRate) => {
                (Some(Field::Rate), "Enter 1 to 10000 sat/vB.")
            }
            Problem::Select(Error::Dust { index, .. }) => {
                (Some(Field::Amount(index)), "Amount below the dust limit.")
            }
            Problem::Select(ref e) => (None, reason(e)),
        }
    }
}
fn reason(error: &ofw_select::Error) -> &'static str {
    use ofw_select::Error::*;
    match error {
        Insufficient { .. } => "Not enough funds including the fee.",
        NoRecipients => "Add a recipient.",
        Frozen(_) => "Unfreeze the selected coins first.",
        Duplicate(_) => "A coin appears twice.",
        InvalidFeeRate => "Check the fee rate.",
        AmountOutOfRange => "Amount exceeds the bitcoin supply.",
        ExcessFee { .. } => "Excess fee. Choose different coins.",
        TooLarge => "Too many inputs or outputs.",
        TooSmall => "Transaction too small.",
        Overflow => "Amount or size is out of range.",
        Dust { .. } => "Amount below the dust limit.",
    }
}
