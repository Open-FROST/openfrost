use super::*;
use preferences::{valid_host, valid_port};

pub(super) struct Entry {
    pub id: NodeId,
    hint: NodeId,
    retained: Option<TextField>,
    value: String,
    error: Option<&'static str>,
}
type Problem = (NodeId, &'static str);

impl Entry {
    fn new(value: String) -> Self {
        Self {
            id: NodeId::next(),
            hint: NodeId::next(),
            retained: None,
            value,
            error: None,
        }
    }
    pub fn row(&mut self, title: &str, limit: usize) -> Column {
        let mut input = self.retained.take().unwrap_or_else(|| {
            crate::text_field()
                .with_name(title)
                .with_id(self.id)
                .required(true)
                .fill_width()
                .max_chars(limit + 1)
                .with_value(&self.value)
        });
        self.describe(&mut input);
        let mut hint = Label::new(self.error.unwrap_or_default()).with_id(self.hint);
        hint.set_hint_error(self.error.is_some());
        Column::new()
            .with_a11y(Role::Group, title)
            .gap(GAP)
            .push(line().push(Label::new(title)).push_flex(1., input))
            .push(hint)
    }
    fn retain(&mut self, root: &mut dyn Widget) {
        if let Some(field) = find::<TextField>(root, self.id) {
            self.retained = Some(std::mem::take(field));
        }
    }
    fn sync(&mut self, root: &mut dyn Widget) -> bool {
        let Some(field) = find::<TextField>(root, self.id) else {
            return false;
        };
        let changed = field.value() != self.value;
        if changed {
            self.value = field.value().to_owned();
        }
        if changed || (!field.has_preedit() && self.error == Some(COMPOSING)) {
            self.error = None;
        }
        self.present(root);
        changed
    }
    fn describe(&self, field: &mut TextField) {
        field.set_invalid(self.error.is_some());
        field.set_described_by(self.error.map(|_| self.hint));
    }
    fn present(&self, root: &mut dyn Widget) {
        if let Some(field) = find::<TextField>(root, self.id) {
            self.describe(field);
        }
        if let Some(hint) = find::<Label>(root, self.hint) {
            hint.set_text(self.error.unwrap_or_default());
            hint.set_hint_error(self.error.is_some());
        }
    }
    fn reject(&mut self, root: &mut dyn Widget, message: &'static str) -> Problem {
        self.error = Some(message);
        self.present(root);
        (self.id, message)
    }
    fn committed(&mut self, root: &mut dyn Widget) -> Result<(), Problem> {
        if find::<TextField>(root, self.id).is_none_or(|field| field.has_preedit()) {
            return Err(self.reject(root, COMPOSING));
        }
        Ok(())
    }
}
const COMPOSING: &str = "Finish editing first.";
pub(super) struct Form {
    pub host: Entry,
    pub port: Entry,
    pub input: Entry,
    pub core: bool,
    pub status: NodeId,
    cookie: bool,
    tls: bool,
}
impl Form {
    pub fn new(source: &crate::Backend) -> Self {
        let (core, cookie, tls) = match source.connection {
            Connection::Core { cookie } => (true, cookie, true),
            Connection::Electrum { tls, .. } => (false, true, tls),
        };
        Self {
            core,
            cookie,
            tls,
            host: Entry::new(source.host.clone()),
            port: Entry::new(source.port.to_string()),
            input: Entry::new(String::new()),
            status: NodeId::next(),
        }
    }
    pub fn options(&self) -> (&'static str, &'static str) {
        match (self.core, self.cookie, self.tls) {
            (true, true, _) => ("Cookie", "Use RPC user"),
            (true, false, _) => ("RPC user", "Use cookie"),
            (false, _, true) => ("TLS on", "Turn TLS off"),
            (false, _, false) => ("TLS off", "Turn TLS on"),
        }
    }
    pub fn clear_input(&mut self) {
        self.input = Entry::new(String::new());
    }
    pub fn sync(&mut self, root: &mut dyn Widget, section: Section) {
        if section == Section::Import {
            self.input.sync(root);
        }
        if section == Section::Backend {
            let host = self.host.sync(root);
            let port = self.port.sync(root);
            if host || port {
                self.message(root, "");
            }
        }
    }
    fn message(&self, root: &mut dyn Widget, message: &str) {
        if let Some(label) = find::<Label>(root, self.status) {
            label.set_text(message);
        }
    }
    fn check(&mut self, root: &mut dyn Widget) -> Result<Option<String>, Problem> {
        if !valid_host(&self.host.value) {
            return Err(self.host.reject(root, "Enter a host name or IP address."));
        }
        if !valid_port(&self.port.value) {
            return Err(self.port.reject(root, "Enter a port from 1 to 65535."));
        }
        let ok = "Host and port look valid.";
        self.message(root, ok);
        Ok(Some(ok.into()))
    }
}
impl Panel {
    pub(super) fn submit(
        &mut self,
        root: &mut dyn Widget,
        act: Action,
    ) -> Result<Option<String>, Problem> {
        if act == Action::Preview {
            return self.preview(root);
        }
        let form = &mut self.form;
        form.message(root, "");
        form.host.committed(root)?;
        form.port.committed(root)?;
        if act == Action::Check {
            return form.check(root);
        }
        // Toggle controls change around the live fields, including any refusal.
        form.host.retain(root);
        form.port.retain(root);
        self.toggle(act);
        Ok(None)
    }
    fn toggle(&mut self, act: Action) {
        let form = &mut self.form;
        if act == Action::Switch {
            form.core = !form.core;
            self.ids.remove(&Action::Option);
            self.ids.remove(&Action::Read(Document::Pin));
        } else if form.core {
            form.cookie = !form.cookie;
        } else {
            form.tls = !form.tls;
        }
        // A second press must target the new choice, never its predecessor.
        self.ids.remove(&act);
        self.next = Some(self.id(act));
        self.dirty = true;
    }
    fn preview(&mut self, root: &mut dyn Widget) -> Result<Option<String>, Problem> {
        let entry = &mut self.form.input;
        entry.committed(root)?;
        let result = preferences::preview(&entry.value, self.info.net())
            .map_err(|e| entry.reject(root, e))?;
        let message = format!("{}. {} refused.", result.summary(), result.refusals.len());
        self.result = Some(result);
        self.go(Section::Results);
        Ok(Some(message))
    }
}
