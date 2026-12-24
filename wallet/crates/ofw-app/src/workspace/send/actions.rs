use super::*;

impl Workspace {
    pub(in crate::workspace) fn send_command(&mut self) {
        let Some(action) = self.flow.pending.take() else {
            return;
        };
        let f = &mut self.flow;
        self.receive.focused = f.origin.take().or(self.receive.focused);
        f.answer = None;
        f.dirty = true;
        f.pressed = true;
        f.next.set(None);
        let mut marked = None;
        if matches!(action, Act::Cancel) {
            f.reset();
        } else {
            let Ok((_, first)) = f.read(self.layer.background_mut()) else {
                return;
            };
            marked = first;
            if first.is_some() {
                f.answer = Some(Answer::Finish);
            } else {
                self.run_send(action);
            }
        }
        self.receive.announcement = self
            .send_warning(marked)
            .map(|w| Announcement::assertive(w.message))
            .or_else(|| self.flow.speech(action));
    }

    fn run_send(&mut self, action: Act) {
        match action {
            Act::Review | Act::Fresh(_) => self.fund(action),
            Act::Pick(index) => self.pick(index, false),
            Act::UnfreezeAndPick(index) => self.pick(index, true),
            Act::Unfreeze(index) => self.unfreeze(index),
            Act::Broadcast => self.post(),
            other => self.flow.apply(other, self.signers.participants()),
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
            self.flow.picked = Some(i);
        }
    }
    // Only the button that says so may unfreeze a coin.
    fn pick(&mut self, i: usize, unfreeze: bool) {
        let Some(coin) = self.coins.rows.get(i) else {
            return;
        };
        let selected = self.flow.selected(&coin.coin);
        if unfreeze != (coin.frozen.get() && !selected) {
            return;
        }
        let picks = self.flow.draft.picks.get_or_insert_with(BTreeSet::new);
        if !picks.remove(&coin.coin.outpoint) {
            coin.frozen.set(false);
            picks.insert(coin.coin.outpoint.clone());
        }
        self.flow.picked = Some(i);
    }

    fn fund(&mut self, action: Act) {
        let coins = self.current_coins();
        let f = &mut self.flow;
        let book = &mut self.receive.book;
        let result = if let Act::Fresh(id) = action {
            let own = |&i: &usize| f.draft.problem(book, &coins) == Some(Problem::Own(i));
            let Some(i) = f.draft.position(id).filter(own) else {
                return;
            };
            f.draft.fresh(i, book, &coins)
        } else {
            f.draft.review(book, &coins, &f.saved).map(|plan| {
                f.stage = if plan.reuse() {
                    Stage::Warning
                } else {
                    Stage::Review
                };
                f.plan = Some(plan);
            })
        };
        f.asked = result.is_err();
        if let Err(problem) = result {
            if f.derived(book, &coins, self.signers.participants())
                .is_none()
            {
                f.answer = Some(Answer::Refused(Warning::problem(&problem).message));
            }
        }
    }

    pub(in crate::workspace) fn current_coins(&self) -> Vec<Coin> {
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
            Act::Remove(id) => self.remove_recipient(id),
            Act::Max => self.first_recipient(false),
            Act::Coins => self.stage = Stage::Coins,
            Act::Auto => {
                self.draft.picks = None;
                self.edit();
            }
            Act::Edit => self.edit(),
            Act::Continue => self.stage = Stage::Review,
            Act::Save if self.invalid_note().is_some() => self.asked = true,
            Act::Save => self.save(),
            Act::Resume(id) => self.resume(id),
            Act::Choose => self.asked = !self.validate(signers),
            Act::Toggle(slot) => self.toggle(slot),
            Act::Start => self.start(),
            Act::Details => {
                self.detail = !self.detail;
                let toggle = self.id(Part::Button(action));
                self.next.set(Some(toggle));
            }
            Act::Sign(slot) => self.sign(slot),
            _ => {}
        }
    }

    fn first_recipient(&mut self, example: bool) {
        let Some(payee) = self.draft.payees.first_mut() else {
            return;
        };
        if example {
            let id = payee.id;
            *payee = Payee::new(EXAMPLE, EXAMPLE_SATS);
            payee.id = id;
        } else {
            ofw_ui::wipe_string(&mut payee.amount);
            payee.amount = "max".into();
        }
    }
    fn save(&mut self) {
        self.saved.push(std::mem::take(&mut self.draft));
        self.reset();
    }
    fn resume(&mut self, id: ItemId) {
        let Some(i) = self.saved.iter().position(|d| d.id == id) else {
            return;
        };
        let draft = self.saved.remove(i);
        if self.draft.has_content() {
            self.save();
        } else {
            self.reset();
        }
        self.draft = draft;
    }
    fn speech(&self, action: Act) -> Option<Announcement> {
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
            Act::Fresh(_) if !self.asked => "New address reserved.".into(),
            _ => return None,
        };
        Some(Announcement::polite(text))
    }

    pub(super) fn describe_problem(p: &Problem) -> (Option<Field>, &'static str) {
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
