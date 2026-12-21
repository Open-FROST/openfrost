use super::*;
use crate::shell::Names;
use ofw_ui::{Dialog, DialogKind};
const WARNING: &str = "Anyone with this file can see every address and payment of this wallet.";
const MIT: &str = include_str!("../../../../../../LICENSE");
const OFL: &str = include_str!("../../../../../assets/fonts/OFL.txt");

#[derive(Default)]
pub(super) struct Queue(Rc<Cell<Option<Request>>>);
enum Request {
    Open(NodeId, Action),
    Close,
    Confirm(NodeId, Document),
    Recover(NodeId, Recovery),
}
#[derive(Clone, Copy)]
enum Recovery {
    List,
    Valid,
}
impl Queue {
    fn partial(&self, id: NodeId, count: usize) -> Sheet {
        let button = |title: &'static str, choice| {
            let queue = self.0.clone();
            Button::new(title).on_press(move |button, cx| {
                queue.set(Some(Request::Recover(id, choice)));
                cx.request_layout(button);
            })
        };
        let buttons = Column::new()
            .gap(GAP)
            .push(self.close("Cancel"))
            .push(button("Skipped labels", Recovery::List))
            .push(button("Show valid labels", Recovery::Valid));
        let unit = if count == 1 { "label" } else { "labels" };
        Sheet::Partial(
            id,
            format!("{count} {unit} skipped. These labels cannot be exported as BIP-329."),
            buttons,
        )
    }
    pub fn request(&self, id: NodeId, act: Action) {
        self.0.set(Some(Request::Open(id, act)));
    }
    fn close(&self, name: &str) -> Button {
        let queue = self.0.clone();
        Button::new(name).on_press(move |button, cx| {
            queue.set(Some(Request::Close));
            cx.request_layout(button);
        })
    }
    fn warning(&self, id: NodeId, doc: Document) -> Sheet {
        let queue = self.0.clone();
        let show = Button::new("Show text").on_press(move |button, cx| {
            queue.set(Some(Request::Confirm(id, doc)));
            cx.request_layout(button);
        });
        Sheet::Warning(
            id,
            doc.title(),
            line().push(self.close("Cancel")).push(show),
        )
    }
    fn explain(&self, id: NodeId, slot: Slot) -> Sheet {
        let title = match slot {
            Slot::Add => "Add keyslot".into(),
            Slot::Replace(n) => format!("Replace keyslot {n}"),
            Slot::Remove(n) => format!("Remove keyslot {n}"),
        };
        Sheet::Explain(id, title, self.close("Done"))
    }
}
pub(crate) enum Sheet {
    Close,
    Partial(NodeId, String, Column),
    Warning(NodeId, &'static str, Row),
    Explain(NodeId, String, Button),
    Read(NodeId, &'static str, String),
}

impl Sheet {
    pub fn apply(self, dialog: &mut Dialog, names: &mut Names) {
        match self {
            Self::Partial(id, message, buttons) => {
                dialog.set_header(DialogKind::Alert, "Export labels", &message, false);
                dialog.set_content(buttons);
                dialog.open_from(Some(id));
            }
            Self::Warning(id, title, buttons) => {
                dialog.set_header(DialogKind::Alert, title, WARNING, false);
                dialog.set_content(buttons);
                dialog.open_from(Some(id));
            }
            Self::Explain(id, title, done) => {
                let note = concat!(
                    "Phase 2 brings keyslot changes. ",
                    "Unlock again to make a change. Keep at least one slot."
                );
                dialog.set_header(DialogKind::Standard, title, note, true);
                dialog.set_content(done);
                dialog.open_from(Some(id));
            }
            Self::Read(id, title, text) => names.inspect_text(id, title.into(), text),
            Self::Close => {
                dialog.close();
            }
        }
    }
}
impl Workspace {
    pub fn settings_sheet(&mut self) -> Option<Sheet> {
        if self.current != Some(Page::Settings) {
            return None;
        }
        let p = &self.panel;
        let q = &p.modal;
        match q.0.take()? {
            Request::Close => Some(Sheet::Close),
            Request::Open(id, Action::Explain(slot)) => Some(q.explain(id, slot)),
            Request::Open(id, Action::Warn(doc)) => Some(q.warning(id, doc)),
            Request::Open(_, Action::Read(Document::Card | Document::Descriptor)) => None,
            Request::Open(id, Action::Read(Document::Labels)) => Some(self.label_reader(id, None)),
            Request::Recover(id, choice)
                if p.ids.get(&Action::Read(Document::Labels)) == Some(&id) =>
            {
                Some(self.label_reader(id, Some(choice)))
            }
            Request::Open(id, Action::Read(doc)) => Some(self.reader(id, doc)),
            Request::Confirm(id, doc) if p.ids.get(&Action::Warn(doc)) == Some(&id) => {
                Some(self.reader(id, doc))
            }
            _ => None,
        }
    }
    fn label_reader(&self, id: NodeId, choice: Option<Recovery>) -> Sheet {
        let title = Document::Labels.title();
        let Ok(labels) = preferences::labels(
            self.panel.info.net(),
            &self.history.rows,
            &self.current_coins(),
            &self.receive.book,
        ) else {
            return Sheet::Read(id, title, "Cannot export this demo wallet.".into());
        };
        match choice {
            None if !labels.skipped.is_empty() => {
                self.panel.modal.partial(id, labels.skipped.len())
            }
            Some(Recovery::List) => Sheet::Read(id, "Skipped labels", labels.skipped.join("\n")),
            _ if labels.json.is_empty() => Sheet::Read(id, title, "No labels.".into()),
            _ => Sheet::Read(id, title, labels.json),
        }
    }
    fn reader(&self, id: NodeId, doc: Document) -> Sheet {
        let text = self
            .document(doc)
            .unwrap_or_else(|_| "Cannot export this demo wallet.".into());
        Sheet::Read(id, doc.title(), text)
    }
    fn document(&self, doc: Document) -> Result<String, ofw_wallet::WalletError> {
        let info = &self.panel.info;
        match doc {
            Document::Name => Ok(info.name.clone()),
            Document::Card if !self.signers.consistent => {
                Err(ofw_wallet::WalletError::InvalidWalletCard)
            }
            Document::Card => info.card(&self.signers.signers),
            Document::Descriptor => info.descriptor().map(|d| d.to_canonical_string()),
            Document::Labels => Err(ofw_wallet::WalletError::InvalidLabelRecord),
            Document::Version => Ok(format!("OpenFROST Wallet {}", env!("CARGO_PKG_VERSION"))),
            Document::License => Ok(MIT.into()),
            Document::Font => Ok(OFL.into()),
            Document::Pin => Ok(pin_text(&info.settings.backend)),
        }
    }
}

fn pin_text(source: &crate::Backend) -> String {
    let Connection::Electrum { pin: Some(pin), .. } = &source.connection else {
        return "No saved certificate.".into();
    };
    let host = if source.host.contains(':') {
        format!("[{}]", source.host)
    } else {
        source.host.clone()
    };
    let hash: String = pin.fingerprint.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "Saved for {host}:{} · Pinned {} · SHA-256 {hash}",
        source.port, pin.date
    )
}
impl Document {
    fn title(self) -> &'static str {
        match self {
            Self::Name => "Wallet name",
            Self::Card => "Wallet card",
            Self::Descriptor => "Descriptor",
            Self::Labels => "BIP-329 labels",
            Self::Pin => "Saved certificate",
            Self::Version => "Version",
            Self::License => "MIT license",
            Self::Font => "Inter · SIL OFL 1.1",
        }
    }
}
