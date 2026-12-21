use super::*;

impl Workspace {
    pub fn adopt_settings(
        &mut self,
        old: &mut Self,
        target: Option<NodeId>,
    ) -> (bool, Option<NodeId>) {
        self.carry_drafts(old);
        let keep = target.is_some_and(|id| self.unchanged_source(old, id));
        let focus = target.filter(|id| stops(old.layer.background()).contains(id));
        std::mem::swap(&mut self.layer, &mut old.layer);
        std::mem::swap(&mut self.panel, &mut old.panel);
        std::mem::swap(&mut self.panel.info, &mut old.panel.info);
        self.current = Some(Page::Settings);
        self.panel.refresh(&old.panel.info, focus);
        (keep, self.panel.next)
    }
    fn unchanged_source(&self, old: &Self, id: NodeId) -> bool {
        let Some((act, _)) = old.panel.ids.iter().find(|(_, control)| **control == id) else {
            return false;
        };
        let a = &self.panel.info;
        let b = &old.panel.info;
        match *act {
            Action::Warn(Document::Card) => a.same_wallet(b) && self.same_card_signers(old),
            Action::Warn(Document::Descriptor) => a.network == b.network,
            Action::Read(Document::Name) => a.name == b.name,
            Action::Read(Document::Labels) => {
                a.network == b.network
                    && self.receive.book == old.receive.book
                    && self.history.rows == old.history.rows
                    && self.current_coins() == old.current_coins()
            }
            Action::Read(Document::Pin) => a.settings.backend == b.settings.backend,
            Action::Explain(Slot::Add) => true,
            Action::Explain(Slot::Replace(n) | Slot::Remove(n)) => {
                a.settings.slots.get(&n) == b.settings.slots.get(&n)
            }
            Action::Read(_) => true,
            _ => false,
        }
    }
    fn same_card_signers(&self, old: &Self) -> bool {
        // Only the public card fields matter. A presence change updates the status bar.
        let signers = &self.signers.signers;
        let before = &old.signers.signers;
        self.signers.consistent == old.signers.consistent
            && signers.len() == before.len()
            && signers.iter().zip(before).all(|(a, b)| {
                a.device_id == b.device_id
                    && a.slot == b.slot
                    && a.name == b.name
                    && a.kind == b.kind
                    && a.manufacturer == b.manufacturer
            })
    }
}
impl Info {
    fn same_wallet(&self, old: &Self) -> bool {
        self.name == old.name
            && self.threshold == old.threshold
            && self.network == old.network
            && self.settings.birthday == old.settings.birthday
    }
}
impl Panel {
    fn refresh(&mut self, old: &Info, focus: Option<NodeId>) {
        match self.section {
            Section::Backend if self.info.settings.backend != old.settings.backend => {
                self.refresh_backend(focus)
            }
            Section::Unlock if self.info.settings.slots != old.settings.slots => {
                self.refresh_slots(old, focus)
            }
            Section::Import | Section::Results if self.info.network != old.network => {
                self.form.clear_input();
                self.go(Section::Wallet);
                if focus.is_none() {
                    self.next = None;
                }
            }
            Section::Wallet if !self.info.same_wallet(old) => self.dirty = true,
            _ => {}
        }
    }
    fn refresh_slots(&mut self, old: &Info, focus: Option<NodeId>) {
        self.dirty = true;
        let slots = &self.info.settings.slots;
        self.ids.retain(|act, id| {
            let Action::Explain(Slot::Replace(n) | Slot::Remove(n)) = act else {
                return true;
            };
            if slots.get(n) == old.settings.slots.get(n) {
                return true;
            }
            if Some(*id) == focus && slots.contains_key(n) {
                *id = NodeId::next();
                self.next = Some(*id);
                return true;
            }
            false
        });
        if self.next.is_none() && focus.is_some_and(|id| !self.ids.values().any(|x| *x == id)) {
            self.next = Some(self.id(Action::Explain(Slot::Add)));
        }
    }
    fn refresh_backend(&mut self, focus: Option<NodeId>) {
        self.dirty = true;
        let replacement = forms::Form::new(&self.info.settings.backend);
        if focus == Some(self.form.host.id) {
            self.next = Some(replacement.host.id);
        }
        if focus == Some(self.form.port.id) {
            self.next = Some(replacement.port.id);
        }
        self.form = replacement;
        let mut replaced = false;
        for action in [Action::Read(Document::Pin), Action::Option, Action::Switch] {
            if self.ids.remove(&action).is_some_and(|id| Some(id) == focus) {
                replaced = true;
            }
        }
        if replaced {
            self.next = Some(self.id(Action::Switch));
        }
    }
}
