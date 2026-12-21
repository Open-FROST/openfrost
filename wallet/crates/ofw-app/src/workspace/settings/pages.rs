use super::*;
use Action::{Explain, Go, Read, Warn};
use Section::*;

impl Panel {
    fn top(&mut self, title: &str) -> Column {
        column().push(
            line()
                .push_flex(1., heading(title))
                .push(self.button("All settings", Go(Index))),
        )
    }
    pub(super) fn index(&mut self) -> Column {
        let wallet = line()
            .push(
                self.button("Backend", Go(Backend))
                    .description("Server and access"),
            )
            .push(
                self.button("Wallet", Go(Wallet))
                    .description("Details, exports and labels"),
            )
            .push(
                self.button("Unlock", Go(Unlock))
                    .description("Wallet keyslots"),
            );
        let app = line()
            .push(
                self.button("Display", Go(Display))
                    .description("Text and motion"),
            )
            .push(
                self.button("About", Go(About))
                    .description("Version and licenses"),
            );
        column()
            .push(heading("Settings"))
            .push(Label::new("Wallet and access").style(TextStyle::Strong))
            .push(wallet)
            .push(Label::new("Application").style(TextStyle::Strong))
            .push(app)
    }
    pub(super) fn wallet(&mut self) -> Column {
        let (t, n) = self.info.threshold;
        let threshold = if n == 0 {
            "Not set".into()
        } else {
            format!("{t} of {n}")
        };
        let name = self.name_row();
        let birthday = ofw_ui::format_grouped_u64(self.info.settings.birthday);
        self.wallet_details(name, threshold, birthday)
    }
    fn name_row(&mut self) -> Row {
        line()
            .push_flex(
                1.,
                Label::new(&self.info.name)
                    .preview()
                    .style(TextStyle::Strong),
            )
            .push(self.button("Read name", Read(Document::Name)))
    }
    fn wallet_details(&mut self, name: Row, threshold: String, birthday: String) -> Column {
        self.top("Wallet")
            .push(name)
            .push(pair("Threshold", Label::new(threshold)))
            .push(pair("Network", Label::new(self.info.network.label())))
            .push(pair("Birthday height", Label::new(birthday)))
            .push(Label::new("Example exports only.").style(TextStyle::Strong))
            .push(Label::new("These cannot recover demo addresses.").muted())
            .push(self.button("Export wallet card", Warn(Document::Card)))
            .push(self.button("Export descriptor", Warn(Document::Descriptor)))
            .push(Label::new("BIP-329 labels").style(TextStyle::Strong))
            .push(
                line()
                    .push(self.button("Import labels", Go(Import)))
                    .push(self.button("Export labels", Read(Document::Labels))),
            )
    }
    pub(super) fn unlock(&mut self) -> Column {
        let mut page = self
            .top("Unlock")
            .push(Label::new("Any keyslot unlocks wallet data."))
            .push(Label::new("Use all factors in one slot.").muted())
            .push(Label::new("Signers keep the key shares.").muted())
            .push(self.button("Add keyslot", Explain(Slot::Add)).primary());
        let numbers: Vec<_> = self.info.settings.slots.keys().copied().collect();
        for slot in numbers {
            page = page.push(self.keyslot(slot));
        }
        page
    }
    fn keyslot(&mut self, slot: u16) -> Column {
        let mut card = Column::new()
            .with_a11y(Role::Group, format!("Keyslot {slot}"))
            .gap(GAP)
            .push(
                Label::new(format!("Keyslot {slot}"))
                    .style(TextStyle::Strong)
                    .decorative(true),
            );
        for factor in &self.info.settings.slots[&slot] {
            card = card.push(Label::new(match factor {
                Factor::Keychain => "OS keychain",
                Factor::TouchId => "Touch ID",
                Factor::Password => "Password",
                Factor::SecurityKey => "Security key",
            }));
        }
        card.push(
            line()
                .push(self.button(format!("Replace {slot}"), Explain(Slot::Replace(slot))))
                .push(self.button(format!("Remove {slot}"), Explain(Slot::Remove(slot)))),
        )
    }
    pub(super) fn display(&mut self) -> Column {
        self.top("Display")
            .push(pair("Text size", Label::new("").with_id(self.size)))
            .push(pair("Motion", Label::new("").with_id(self.motion)))
            .push(Label::new("Use the View menu to change these.").muted())
    }
    pub(super) fn about(&mut self) -> Column {
        let mut page = self.top("About");
        for (name, doc, word) in [
            ("Version", Document::Version, env!("CARGO_PKG_VERSION")),
            ("MIT license", Document::License, "OpenFROST Wallet"),
            ("Inter license", Document::Font, "Inter · SIL OFL 1.1"),
        ] {
            page = page.push(
                line()
                    .push(self.button(name, Read(doc)))
                    .push(Label::new(word)),
            );
        }
        page
    }
    pub(super) fn import(&mut self) -> Column {
        let limit = format!(
            "Up to {} characters, {} lines.",
            ofw_ui::format_grouped_u64(preferences::MAX_INPUT as u64),
            preferences::MAX_LINES
        );
        column()
            .push(
                line()
                    .push_flex(1., heading("Import"))
                    .push(self.button("Back to wallet", Go(Wallet))),
            )
            .push(Label::new("Paste sample BIP-329 text only."))
            .push(Label::new(limit).muted())
            .push(self.form.input.row("BIP-329 text", preferences::MAX_INPUT))
            .push(self.button("Preview import", Action::Preview).primary())
    }
    pub(super) fn results(&mut self) -> Column {
        let mut page = column().push(
            line()
                .push_flex(1., heading("Preview"))
                .push(self.button("Edit text", Go(Import))),
        );
        if let Some(p) = &self.result {
            page = page
                .push(Label::new(p.summary()).style(TextStyle::Strong))
                .push(Label::new("No changes saved.").muted())
                .push(Label::new(count(p.refusals.len(), "refusal")).style(TextStyle::Strong));
            for why in &p.refusals {
                page = page.push(Label::new(why));
            }
        }
        page
    }
}
fn count(n: usize, unit: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {unit}{s}")
}
impl Preview {
    pub(super) fn summary(&self) -> String {
        format!("Would apply {}", count(self.labels, "label"))
    }
}

impl Panel {
    pub(super) fn backend(&mut self) -> Column {
        let core = self.form.core;
        let (title, switch) = if core {
            ("Bitcoin Core", "Use Electrum")
        } else {
            ("Electrum", "Use Bitcoin Core")
        };
        let mut page = self
            .top("Backend")
            .push(Label::new("The demo doesn't connect.").muted())
            .push(
                line()
                    .push_flex(1., Label::new(title).style(TextStyle::Strong))
                    .push(self.button(switch, Action::Switch)),
            );
        if !core {
            page = page.push(Label::new("The server can group your addresses.").muted());
        }
        self.backend_fields(page)
    }
    fn check_button(&mut self) -> Column {
        Column::new()
            .with_a11y(Role::Group, "Validation")
            .gap(GAP)
            .push(self.button("Check settings", Action::Check).primary())
            .push(Label::new("").with_id(self.form.status))
    }
    fn backend_fields(&mut self, mut page: Column) -> Column {
        let (mode, option) = self.form.options();
        page = page
            .push(
                line()
                    .push_flex(1., Label::new(mode))
                    .push(self.button(option, Action::Option)),
            )
            .push(self.form.host.row("Host", preferences::HOST_LEN))
            .push(self.form.port.row("Port", preferences::PORT_LEN))
            .push(self.check_button());
        if !self.form.core {
            if matches!(
                self.info.settings.backend.connection,
                Connection::Electrum { pin: Some(_), .. }
            ) {
                page = page.push(
                    line()
                        .push(self.button("Saved pin", Read(Document::Pin)))
                        .push(Label::new("Original server").muted()),
                );
            } else {
                page = page.push(Label::new("No saved certificate.").muted());
            }
        }
        page
    }
}
