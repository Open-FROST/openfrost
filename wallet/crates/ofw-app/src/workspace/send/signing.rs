use super::*;
use crate::{Signer, SignerTransport};
use ofw_ui::SignerTile;

impl Flow {
    fn needed(&self) -> usize {
        usize::from(self.threshold.0)
    }

    pub(super) fn toggle(&mut self, slot: u16) {
        if self.stage != Stage::Pick || !self.checks.contains_key(&slot) {
            return;
        }
        if !self.choices.remove(&slot) {
            self.choices.insert(slot);
        }
        self.next.set(self.checks.get(&slot).map(|ids| ids.check));
    }

    pub(super) fn start(&mut self) {
        if self.choices.len() == self.needed() && self.stage == Stage::Pick {
            self.stage = Stage::Signing;
        }
    }

    pub(super) fn sign(&mut self, slot: u16) {
        if self.stage != Stage::Signing || !self.choices.contains(&slot) {
            return;
        }
        self.signed.insert(slot);
        self.next.set(self.checks.get(&slot).map(|s| s.response));
        if self.signed.len() == self.needed() {
            self.stage = Stage::Ready;
        }
    }

    pub(super) fn signing(&mut self, signers: &[Signer], theme: &Theme) -> Column {
        let Some(model) = self.labelled() else {
            return Column::new();
        };
        let mut page = self.page("Review and sign");
        page = page.push(TxDiagram::new(model));
        page = self.fees(page);
        page = page.push(Label::new(format!("Label · {}", self.draft.label)).preview());
        page = page.push(self.button("Payment details", Act::Details));
        if self.stage == Stage::Pick {
            page = self.choose(page, signers, theme);
        } else {
            page = self.responses(page, signers, theme);
        }
        if self.stage == Stage::Ready {
            page = page
                .push(
                    Label::new("Ready to broadcast")
                        .style(TextStyle::Strong)
                        .color(theme.ok),
                )
                .push(self.button("Broadcast", Act::Broadcast).primary());
        } else if self.signed.is_empty() {
            page = page.push(self.button("Edit payment", Act::Edit));
        }
        page.push(self.button("Cancel draft", Act::Cancel))
    }

    fn choose(&mut self, mut page: Column, signers: &[Signer], theme: &Theme) -> Column {
        let (need, total) = self.threshold;
        page = page.push(Label::new(format!("Choose {need} of {total}")).style(TextStyle::Strong));
        if self.next.get().is_none() {
            self.next
                .set(self.checks.values().next().map(|ids| ids.check));
        }
        for s in signers {
            let slot = s.slot;
            let pending = self.pending.clone();
            let checked = self.choices.contains(&slot);
            let tile = SignerTile::choice(
                slot,
                crate::signers::name(s),
                self.lines(s, theme),
                self.checks[&slot].check,
                checked,
                move |_, _, _| pending.set(Some(Act::Toggle(slot))),
            );
            page = page.push(tile.with_id(self.checks[&slot].group));
        }
        let count = self.choices.len();
        page.push(Label::new(format!("{count} selected"))).push(
            self.button("Start demo", Act::Start)
                .primary()
                .disabled(count != self.needed()),
        )
    }

    fn lines(&self, s: &Signer, theme: &Theme) -> Column {
        let mut lines = Column::new().gap(GAP);
        if self.stage == Stage::Pick {
            lines = lines
                .push(Label::new(format!("Signer {}", s.slot)).style(TextStyle::Small))
                .push(crate::signers::DeviceLine::new(s, theme));
        }
        lines = lines
            .push(Label::new(s.kind.label()).muted().style(TextStyle::Small))
            .push(self.signer_state(s, theme))
            .push(Label::new(NOTICE).style(TextStyle::Small).muted());
        if s.backup != crate::BackupStatus::Confirmed {
            lines = lines.push(Label::new(s.backup.text()).color(theme.wait));
        }
        lines
    }

    fn signer_state(&self, s: &Signer, theme: &Theme) -> Label {
        if self.stage == Stage::Pick {
            return Label::new("Not asked");
        }
        if self.signed.contains(&s.slot) {
            return Label::new("Signed").color(theme.ok);
        }
        Label::new(match s.kind {
            SignerTransport::Usb => "Plug in",
            SignerTransport::Qr => "Show QR",
            SignerTransport::Nostr => "Asked over Nostr",
            SignerTransport::File => "Open a file",
        })
    }

    fn responses(&mut self, mut page: Column, signers: &[Signer], theme: &Theme) -> Column {
        for s in signers {
            if self.choices.contains(&s.slot) {
                page = page.push(self.simulation(s, theme));
            }
        }
        page
    }

    fn simulation(&mut self, s: &Signer, theme: &Theme) -> impl Widget {
        let slot = s.slot;
        let Slot {
            group,
            response,
            action,
            ..
        } = self.checks[&slot];
        let lines = self.lines(s, theme);
        let name = crate::signers::name(s);
        let tile = if self.signed.contains(&slot) {
            SignerTile::card(slot, name, lines, Marker::response(response, slot))
        } else {
            let button = self
                .button(format!("Sign as {slot}"), Act::Sign(slot))
                .with_id(action);
            if self.next.get().is_none() {
                self.next.set(Some(action));
            }
            SignerTile::overview(slot, name, lines, button)
        };
        tile.with_id(group)
    }
}

impl Workspace {
    pub(in crate::workspace) fn move_picker(&self, cx: &mut EventCx, event: &Event) -> bool {
        use ofw_ui::Key;
        let Event::Key {
            key: key @ (Key::Up | Key::Down),
            mods,
            down: true,
        } = *event
        else {
            return false;
        };
        if self.current != Some(Page::Send) || self.flow.stage != Stage::Pick || mods.any() {
            return false;
        }
        let checks: Vec<_> = self.flow.checks.values().map(|s| s.check).collect();
        let Some(i) = checks.iter().position(|&id| cx.is_focused(self, id)) else {
            return false;
        };
        let next = if key == Key::Down {
            i + 1
        } else {
            i.saturating_sub(1)
        };
        if let Some(&id) = checks.get(next) {
            cx.request_focus(self, Some(id));
        }
        true
    }
}
