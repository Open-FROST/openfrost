use super::{name, Action, Directory, Sheet, GAP, WARNING};
use crate::{Signer, SignerBadge};
use ofw_ui::widgets::label::LabelPage;
use ofw_ui::{Button, Column, CrossAlign, Label, Row, TextStyle};

#[derive(Clone, Copy)]
pub(super) enum Page {
    Identity,
    Checks,
    Inspect(Field, bool, usize),
}

#[derive(Clone, Copy)]
pub(super) enum Field {
    Name,
    Manufacturer,
    Model,
    Scope,
    Date,
    Phone,
    Health,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Manufacturer => "manufacturer",
            Self::Model => "model",
            Self::Scope => "check scope",
            Self::Date => "check date",
            Self::Phone => "phone check",
            Self::Health => "last health check",
        }
    }
    fn parent(self) -> Page {
        match self {
            Self::Name | Self::Manufacturer | Self::Model => Page::Identity,
            _ => Page::Checks,
        }
    }
    fn raw(self, s: &Signer) -> &str {
        match (self, &s.badge) {
            (Self::Name, _) => &s.name,
            (Self::Manufacturer, _) => &s.manufacturer,
            (Self::Model, _) => &s.model,
            (Self::Health, _) => s.last_health_check.as_deref().unwrap_or("Never"),
            (Self::Scope, SignerBadge::Checked { what, .. }) => what,
            (Self::Date, SignerBadge::Checked { when, .. }) => when,
            (
                Self::Phone,
                SignerBadge::NotChecked {
                    phone_check: Some(note),
                },
            ) => note,
            _ => "",
        }
    }
}

pub(super) struct Details<'a> {
    owner: &'a Directory,
    s: &'a Signer,
}

impl<'a> Details<'a> {
    pub(super) fn new(owner: &'a Directory, s: &'a Signer) -> Self {
        Self { owner, s }
    }

    pub(super) fn sheet(&self, page: Page) -> Sheet {
        let title = format!("Signer {} details", self.s.slot);
        let (title, summary, body) = match page {
            Page::Identity => (title, "Device · Page 1 of 2".into(), self.identity()),
            Page::Checks => (
                title,
                "Checks and backup · Page 2 of 2".into(),
                self.checks(),
            ),
            Page::Inspect(field, points, index) => self.inspect(field, points, index),
        };
        Sheet::Open {
            opener: self.owner.cards[&self.s.slot].details,
            title,
            summary,
            body,
        }
    }

    fn button(&self, title: &str, page: Page) -> Button {
        self.owner.button(title, Action::Details(self.s.slot, page))
    }

    fn summary(&self, step: Button) -> Column {
        let nav = Row::new()
            .gap(GAP)
            .push(step)
            .push(self.owner.button("Done", Action::Close));
        Column::new().gap(GAP).push(nav)
    }

    fn identity(&self) -> Column {
        let slot = Label::new(format!("Slot {}", self.s.slot)).style(TextStyle::Strong);
        let link = Row::new()
            .gap(GAP)
            .push(slot)
            .push(Label::new("Transport").muted())
            .push(Label::new(self.s.kind.label()));
        self.summary(self.button("Next", Page::Checks))
            .push(link)
            .push(self.row(Field::Name))
            .push(self.row(Field::Manufacturer))
            .push(self.row(Field::Model))
    }

    fn inspect_button(&self, field: Field) -> Button {
        self.button(
            &format!("Inspect {}", field.label()),
            Page::Inspect(field, false, 0),
        )
    }

    fn row(&self, field: Field) -> Row {
        let value = if matches!(field, Field::Name) {
            name(self.s)
        } else {
            field.raw(self.s)
        };
        Row::new()
            .gap(GAP)
            .align(CrossAlign::Center)
            .push(self.inspect_button(field))
            .push_flex(1., Label::new(value).preview())
    }

    fn checks(&self) -> Column {
        let backup = if self.s.backup_confirmed {
            "Backup confirmed"
        } else {
            WARNING
        };
        let page = self
            .summary(self.button("Previous", Page::Identity))
            .push(Label::new(backup).style(TextStyle::Strong));
        let page = match &self.s.badge {
            SignerBadge::Checked { .. } => page
                .push(Label::new("Manufacturer checked"))
                .push(self.row(Field::Scope))
                .push(self.row(Field::Date)),
            SignerBadge::NotChecked { phone_check } => {
                let page = page.push(Label::new("Manufacturer not checked"));
                if let Some(note) = phone_check {
                    page.push(self.inspect_button(Field::Phone))
                        .push(Label::new(note).preview().style(TextStyle::Small))
                } else {
                    page
                }
            }
        };
        self.health(page)
    }
    fn health(&self, page: Column) -> Column {
        if self.s.last_health_check.is_some() {
            page.push(self.row(Field::Health))
        } else {
            page.push(
                Row::new()
                    .gap(GAP)
                    .push(Label::new("Last health check").muted())
                    .push(Label::new("Never")),
            )
        }
    }

    fn inspect(&self, field: Field, points: bool, index: usize) -> (String, String, Column) {
        let page = LabelPage::new(field.raw(self.s), points, index);
        let pages = page.pages();
        let title = format!("Signer {} {}", self.s.slot, field.label());
        let step = |i| Page::Inspect(field, points, i);
        let mode = if points {
            "Sanitized text"
        } else {
            "Code points"
        };
        let nav = Row::new()
            .gap(GAP)
            .push(
                self.button("Previous", step(index.saturating_sub(1)))
                    .disabled(index == 0),
            )
            .push(
                self.button("Next", step(index + 1))
                    .disabled(index + 1 == pages),
            )
            .push(self.button(mode, Page::Inspect(field, !points, 0)))
            .push(self.button("Back", field.parent()));
        let body = Column::new().gap(GAP).push(nav).push(page);
        (title, format!("Page {} of {pages}", index + 1), body)
    }
}
