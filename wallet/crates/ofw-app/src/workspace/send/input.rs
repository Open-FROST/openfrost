use super::*;
impl Flow {
    pub(super) fn retain_fields(&mut self, root: &mut dyn Widget) {
        if self.detail || !matches!(self.stage, Stage::Compose | Stage::Review) {
            self.fields.clear();
            return;
        }
        self.fields.retain(|key, _| {
            matches!(key, Field::Label | Field::Note(_)) == (self.stage == Stage::Review)
        });
        for id in self.fields.values() {
            if let Some(field) = crate::receive::find::<TextField>(root, *id) {
                field.set_invalid(false);
                field.set_described_by(None);
                self.retained.insert(*id, std::mem::take(field));
            }
        }
    }

    pub(super) fn field(
        &mut self,
        key: Field,
        title: &str,
        value: impl FnOnce(&Draft) -> &str,
    ) -> TextField {
        let id = *self.fields.entry(key).or_insert_with(NodeId::next);
        let value = value(&self.draft);
        if let Some(field) = self.retained.remove(&id) {
            if field.value() == value {
                return field.with_name(title);
            }
        }
        let required = !matches!(key, Field::Note(_) | Field::Amount(_));
        crate::text_field()
            .with_id(id)
            .with_name(title)
            .fill_width()
            .max_chars(FIELD_LIMIT)
            .with_value(value)
            .required(required)
    }

    pub(super) fn read(&mut self, view: &mut dyn Widget) -> Result<BTreeSet<Field>, Field> {
        let mut blocked = BTreeSet::new();
        let mut missing = Vec::new();
        for (&key, &id) in &self.fields {
            let Some(field) = crate::receive::find::<TextField>(view, id) else {
                missing.push(key);
                continue;
            };
            if field.has_preedit() {
                blocked.insert(key);
            }
            if Self::store_field(&mut self.draft, self.plan.as_ref(), key, field.value()).is_err() {
                missing.push(key);
            }
        }
        if let Some(&key) = missing.first() {
            for absent in missing {
                self.fields.remove(&absent);
            }
            return Err(key);
        }
        Ok(blocked)
    }

    fn store_field(
        draft: &mut Draft,
        plan: Option<&Plan>,
        key: Field,
        text: &str,
    ) -> Result<(), Field> {
        let current = match key {
            Field::Address(i) => &mut draft.payees.get_mut(i).ok_or(key)?.address,
            Field::Amount(i) => &mut draft.payees.get_mut(i).ok_or(key)?.amount,
            Field::Rate => &mut draft.rate,
            Field::Label => &mut draft.label,
            Field::Note(i) => {
                let Some(input) = plan.and_then(|p| p.diagram().inputs.get(i)) else {
                    return Ok(());
                };
                if draft.notes.get(&input.outpoint).map(String::as_str) == Some(text) {
                    return Ok(());
                }
                draft.notes.entry(input.outpoint.clone()).or_default()
            }
        };
        if current != text {
            ofw_ui::wipe_string(current);
            *current = text.to_owned();
        }
        Ok(())
    }

    fn invalid_note(&self) -> Option<Field> {
        let inputs = &self.plan.as_ref()?.diagram().inputs;
        self.fields.keys().copied().find(|key| {
            let Field::Note(i) = key else {
                return false;
            };
            inputs
                .get(*i)
                .and_then(|input| self.draft.notes.get(&input.outpoint))
                .is_some_and(|value| !value.is_empty() && !crate::issuance::valid_label(value))
        })
    }
    pub(super) fn submission(&mut self, root: &mut dyn Widget) -> Option<Act> {
        let pending = self.pending.take();
        let action = pending.or_else(|| self.waiting.as_ref().map(|w| w.1))?;
        if matches!(action, Act::Cancel) {
            return Some(action);
        }
        let Ok(blocked) = self.read(root) else {
            return self.cancel_action();
        };
        if pending.is_none() && self.cancelled(root, &blocked) {
            return self.cancel_action();
        }
        if let Some(&key) = blocked.first() {
            self.queue_action(key, blocked, action);
            return None;
        }
        self.waiting = None;
        self.previous_error = None;
        if let Some(key) = self
            .invalid_note()
            .filter(|_| matches!(action, Act::Choose | Act::Save))
        {
            const NOTE: &str = "Use 1 to 80 characters or leave blank.";
            self.error = Some(Warning::hint(Some(key), NOTE));
            self.dirty = true;
            return None;
        }
        Some(action)
    }

    fn queue_action(&mut self, key: Field, blocked: BTreeSet<Field>, action: Act) {
        let previous = self.waiting.replace((blocked, action));
        if let Some((fields, _)) = previous {
            if fields.first() == Some(&key) {
                return;
            }
        } else {
            self.previous_error = self.error.take();
        }
        self.error = Some(Warning::hint(Some(key), "Finish editing the field first."));
        self.dirty = true;
    }

    pub(super) fn input<'a>(
        &self,
        root: &'a mut dyn Widget,
        key: Field,
    ) -> Option<&'a mut TextField> {
        crate::receive::find(root, *self.fields.get(&key)?)
    }

    fn cancelled(&mut self, root: &mut dyn Widget, blocked: &BTreeSet<Field>) -> bool {
        let Some((before, _)) = &self.waiting else {
            return false;
        };
        for &key in before.difference(blocked) {
            let Some(field) = self.input(root, key) else {
                return true;
            };
            if !field.committed_preedit() {
                self.refused = field.validation_error().is_some();
                return true;
            }
        }
        false
    }

    fn cancel_action(&mut self) -> Option<Act> {
        // Native cancellation can arrive after focus has moved to another field.
        self.preserve_focus = self.waiting.is_some();
        self.waiting = None;
        self.error = self.previous_error.take();
        self.dirty = true;
        None
    }
}
