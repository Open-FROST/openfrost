use super::*;

impl Flow {
    pub(super) fn compose(&mut self, theme: &Theme) -> Column {
        let example = self.button("Fill example", Act::Example);
        // A page warning can scroll out of view when a later recipient has focus.
        if self.error.as_ref().is_some_and(|w| w.key.is_none()) && self.next.get().is_none() {
            self.next.set(Some(example.id()));
        }
        let top = Row::new()
            .align(CrossAlign::Center)
            .push_flex(1., heading("Send"))
            .push(example);
        let mut page = Column::new()
            .gap(GAP)
            .padding(Padding::xy(MARGIN, GAP))
            .push(top);
        page = self.hint(page, None, theme);
        for i in 0..self.draft.payees.len() {
            page = page.push(self.recipient(i, theme));
        }
        let rate = self.field(Field::Rate, "Fee rate", |d| &d.rate);
        page = page.push(
            Row::new()
                .gap(GAP)
                .align(CrossAlign::Center)
                .push(Label::new("Fee rate (sat/vB)"))
                .push_flex(1., editor(rate)),
        );
        page = self.hint(page, Some(Field::Rate), theme);
        self.controls(page)
    }
    fn controls(&self, page: Column) -> Column {
        let mode = match &self.draft.picks {
            None => "Automatic · confirmed only".into(),
            Some(p) => format!("{} picked", p.len()),
        };
        let coins = Row::new()
            .gap(GAP)
            .align(CrossAlign::Center)
            .push(self.button("Coin control", Act::Coins))
            .push(Label::new(mode).muted());
        self.commands(page.push(coins))
    }

    fn commands(&self, mut page: Column) -> Column {
        page = page.push(
            Row::new()
                .gap(GAP)
                .push(self.button("Review", Act::Review).primary())
                .push(self.button("Add recipient", Act::Add))
                .push(self.button("Cancel draft", Act::Cancel)),
        );
        for i in 0..self.saved.len() {
            page = page.push(self.button(format!("Resume draft {}", i + 1), Act::Resume(i)));
        }
        page
    }

    fn recipient(&mut self, i: usize, theme: &Theme) -> Column {
        let n = i + 1;
        let address = self
            .field(Field::Address(i), &format!("Address {n}"), |d| {
                &d.payees[i].address
            })
            .placeholder("Signet address or bitcoin: link");
        let title = format!("Recipient {n} · Address or payment link");
        let page = Column::new()
            .gap(GAP)
            .push(Label::new(title).style(TextStyle::Strong))
            .push(editor(address));
        let mut page = self.hint(page, Some(Field::Address(i)), theme);
        if self.error == Some(Warning::problem(&Problem::Own(i))) {
            page = page.push(self.button("Use a new address", Act::Fresh(i)));
        }
        self.amount(page, i, theme)
    }
    fn amount(&mut self, page: Column, i: usize, theme: &Theme) -> Column {
        let n = i + 1;
        let amount = self
            .field(Field::Amount(i), &format!("Amount {n} in sats"), |d| {
                &d.payees[i].amount
            })
            .placeholder("Or use link amount");
        let action = if self.draft.payees.len() == 1 {
            self.button("Send max", Act::Max)
        } else {
            self.button(format!("Remove {n}"), Act::Remove(i))
        };
        let row = Row::new()
            .gap(GAP)
            .align(CrossAlign::Center)
            .push(Label::new("Sats"))
            .push_flex(1., editor(amount))
            .push(action);
        self.hint(page.push(row), Some(Field::Amount(i)), theme)
    }

    pub(super) fn hint(&mut self, page: Column, field: Option<Field>, theme: &Theme) -> Column {
        let Some(Warning { key, message, .. }) = &self.error else {
            return page;
        };
        if *key != field {
            return page;
        }
        let hint = Label::new(*message)
            .style(TextStyle::Small)
            .color(theme.bad);
        self.hint = Some(hint.id());
        page.push(hint)
    }

    pub(super) fn coins(&mut self, coins: &Records<Output>, theme: &Theme) -> Column {
        let controls = self
            .controls
            .take()
            .unwrap_or_else(|| coin_controls::Controls::new(coins));
        let title = self.page("Coin control");
        let mut page = self
            .hint(title, None, theme)
            .push(Label::new("Pick inputs or return to automatic selection.").muted())
            .push(
                Row::new()
                    .gap(GAP)
                    .push(
                        self.button("Use coins", Act::Edit)
                            .with_id(controls.done)
                            .primary(),
                    )
                    .push(self.button("Automatic", Act::Auto).with_id(controls.auto)),
            );
        for (i, (output, ids)) in coins.rows.iter().zip(&controls.rows).enumerate() {
            page = page.push(self.coin_row(i, output, ids, theme));
        }
        self.controls = Some(controls);
        page
    }
    pub(super) fn selected(&self, coin: &Coin) -> bool {
        self.draft
            .picks
            .as_ref()
            .is_some_and(|p| p.contains(&coin.outpoint))
    }
    fn pick_button(&self, i: usize, output: &Output, id: NodeId) -> Button {
        let n = i + 1;
        let verb = if self.selected(&output.coin) {
            "Remove"
        } else if output.frozen.get() {
            "Unfreeze and pick"
        } else {
            "Pick"
        };
        let button = self.button(format!("{verb} {n}"), Act::Pick(i)).with_id(id);
        if self.picked == Some(i) {
            self.next.set(Some(button.id()));
        }
        button
    }
    fn coin_details(&self, n: usize, coin: &Coin, ids: &coin_controls::RowIds) -> Row {
        let label = coin.label.as_deref().unwrap_or("No label");
        Row::new()
            .gap(GAP)
            .push(
                self.readers
                    .button(
                        format!("ID {n}"),
                        "Selected outpoint",
                        crate::outpoint::validated(&coin.outpoint),
                    )
                    .with_id(ids.outpoint),
            )
            .push(
                self.readers
                    .button(format!("Label {n}"), "Coin label", label)
                    .with_id(ids.label),
            )
    }
    fn coin_row(
        &self,
        i: usize,
        output: &Output,
        ids: &coin_controls::RowIds,
        theme: &Theme,
    ) -> Column {
        let n = i + 1;
        let coin = &output.coin;
        let button = self.pick_button(i, output, ids.pick);
        let title = if coins::missing(coin) {
            "Needs a label"
        } else {
            coin.label.as_deref().unwrap_or_default()
        };
        let line = Row::new()
            .align(CrossAlign::Center)
            .gap(GAP)
            .push_flex(1., Label::new(title).preview())
            .push(button);
        let body = Column::new()
            .gap(GAP)
            .with_a11y(Role::Group, format!("Coin {n}"))
            .push(line)
            .push(coin_amount(n, coin))
            .push(self.coin_details(n, coin, ids));
        self.coin_warnings(body, output, i, ids, theme)
    }
    fn coin_warnings(
        &self,
        mut body: Column,
        output: &Output,
        i: usize,
        ids: &coin_controls::RowIds,
        theme: &Theme,
    ) -> Column {
        let n = i + 1;
        let coin = &output.coin;
        if output.frozen.get() && self.selected(coin) {
            body = body
                .push(Label::new("Selected coin is frozen.").color(theme.wait))
                .push(
                    self.button(format!("Unfreeze {n}"), Act::Unfreeze(i))
                        .with_id(ids.unfreeze),
                );
        }
        if coin.reuse.is_some() {
            body = body.push(Label::new("Address reused").color(theme.wait));
        }
        body
    }
}

impl Flow {
    pub(super) fn add_recipient(&mut self) {
        let id = NodeId::next();
        self.fields
            .insert(Field::Address(self.draft.payees.len()), id);
        self.next.set(Some(id));
        self.draft.payees.push(Payee::default());
    }

    pub(super) fn remove_recipient(&mut self, i: usize) {
        if self.draft.payees.len() <= 1 || i >= self.draft.payees.len() {
            return;
        }
        self.draft.payees.remove(i);
        self.fields.remove(&Field::Address(i));
        self.fields.remove(&Field::Amount(i));
        for j in i..self.draft.payees.len() {
            for field in [Field::Address, Field::Amount] {
                if let Some(id) = self.fields.remove(&field(j + 1)) {
                    self.fields.insert(field(j), id);
                }
            }
        }
        let target = i.min(self.draft.payees.len().saturating_sub(1));
        self.next
            .set(self.fields.get(&Field::Address(target)).copied());
    }
}

fn coin_amount(n: usize, coin: &Coin) -> Amount {
    let state = if coin.confirmations == 0 {
        "Unconfirmed"
    } else {
        "Confirmed"
    };
    Amount::new(format!("Coin {n} amount"), Some(coin.amount), state)
}
