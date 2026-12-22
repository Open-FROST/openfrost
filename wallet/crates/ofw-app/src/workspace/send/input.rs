use super::*;
impl Flow {
    pub(super) fn field(&mut self, key: Field, title: &str, value: String) -> TextField {
        if self.marked.as_ref().is_some_and(|(k, _)| *k == key) {
            if let Some((_, field)) = self.marked.take() {
                self.fields.insert(key, field.id());
                return field;
            }
        }
        let required = !matches!(key, Field::Note(_) | Field::Amount(_));
        let id = *self.fields.entry(key).or_insert_with(NodeId::next);
        crate::text_field()
            .with_id(id)
            .with_name(title)
            .fill_width()
            .max_chars(FIELD_LIMIT)
            .with_value(value)
            .required(required)
    }

    pub(super) fn read(&mut self, view: &mut dyn Widget) -> Result<(), Field> {
        let mut composing = None;
        for (&key, &id) in &self.fields {
            let field = crate::receive::find::<TextField>(view, id).ok_or(key)?;
            if field.has_preedit() {
                composing.get_or_insert(key);
            }
            let text = field.value().to_owned();
            match key {
                Field::Address(i) => self.draft.payees.get_mut(i).ok_or(key)?.address = text,
                Field::Amount(i) => self.draft.payees.get_mut(i).ok_or(key)?.amount = text,
                Field::Rate => self.draft.rate = text,
                Field::Label => self.draft.label = text,
                Field::Note(i) => {
                    if let Some(input) = self.plan.as_ref().and_then(|p| p.diagram().inputs.get(i))
                    {
                        self.draft.notes.insert(input.outpoint.clone(), text);
                    }
                }
            }
        }
        composing.map_or(Ok(()), Err)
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
        let action = self
            .pending
            .take()
            .or_else(|| self.committed_action(root))?;
        let already_waiting = self.waiting.take().is_some();
        if matches!(action, Act::Cancel) {
            return Some(action);
        }
        if let Err(key) = self.read(root) {
            let id = *self.fields.get(&key)?;
            let field = crate::receive::find::<TextField>(root, id)?;
            if !field.has_preedit() {
                self.fields.remove(&key);
                return None;
            }
            self.queue_action(key, action, field, already_waiting);
        } else if let Some(key) = self
            .invalid_note()
            .filter(|_| matches!(action, Act::Choose | Act::Save))
        {
            self.error = Some((Some(key), "Use 1 to 80 characters or leave blank.".into()));
        } else {
            return Some(action);
        }
        self.dirty = true;
        None
    }
    fn queue_action(&mut self, key: Field, action: Act, field: &mut TextField, waiting: bool) {
        if !waiting {
            self.previous_error = self.error.take();
        }
        self.waiting = Some((key, action, field.value().into()));
        self.marked = Some((key, std::mem::take(field)));
        self.error = Some((Some(key), "Finish editing the field first.".into()));
    }

    fn committed_action(&mut self, root: &mut dyn Widget) -> Option<Act> {
        let (key, _, _) = self.waiting.as_ref()?;
        let id = *self.fields.get(key)?;
        let field = crate::receive::find::<TextField>(root, id)?;
        if field.has_preedit() {
            return None;
        }
        let (key, action, before) = self.waiting.take()?;
        let commit = field.committed_preedit() || field.value() != before;
        if !commit {
            field.set_invalid(false);
            field.set_described_by(None);
            if field.validation_error().is_some() {
                self.restore = Some((key, id));
            }
            self.error = self.previous_error.take();
            self.next.set(Some(id));
            self.dirty = true;
        }
        commit.then_some(action)
    }
}
