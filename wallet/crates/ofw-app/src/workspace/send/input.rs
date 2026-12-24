use super::*;

// Fields sort as the page shows them, one recipient after another.
impl Ord for Field {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let place = |field: &Self| match *field {
            Self::Address(i) => (0, i, 0),
            Self::Amount(i) => (0, i, 1),
            Self::Rate => (1, 0, 0),
            Self::Label => (2, 0, 0),
            Self::Note(i) => (3, i, 0),
        };
        place(self).cmp(&place(other))
    }
}
impl PartialOrd for Field {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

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

    pub(super) fn read(&mut self, view: &mut dyn Widget) -> Result<(bool, Option<Field>), Field> {
        let mut changed = false;
        let mut marked = None;
        let mut missing = None;
        self.fields.retain(|&key, &mut id| {
            let field = crate::receive::find::<TextField>(view, id);
            let result = field.and_then(|field| {
                if field.has_preedit() {
                    marked.get_or_insert(key);
                }
                Self::store_field(&mut self.draft, self.plan.as_ref(), key, field.value())
            });
            if let Some(edit) = result {
                changed |= edit;
                true
            } else {
                missing.get_or_insert(key);
                false
            }
        });
        missing.map_or(Ok((changed, marked)), Err)
    }

    fn store_field(draft: &mut Draft, plan: Option<&Plan>, key: Field, text: &str) -> Option<bool> {
        let current = match key {
            Field::Address(i) => &mut draft.payees.get_mut(i)?.address,
            Field::Amount(i) => &mut draft.payees.get_mut(i)?.amount,
            Field::Rate => &mut draft.rate,
            Field::Label => &mut draft.label,
            Field::Note(i) => {
                let input = plan?.diagram().inputs.get(i)?;
                if draft.notes.get(&input.outpoint).map(String::as_str) == Some(text) {
                    return Some(false);
                }
                draft.notes.entry(input.outpoint.clone()).or_default()
            }
        };
        if current == text {
            return Some(false);
        }
        ofw_ui::wipe_string(current);
        *current = text.to_owned();
        Some(true)
    }

    pub(super) fn invalid_note(&self) -> Option<Field> {
        let inputs = &self.plan.as_ref()?.diagram().inputs;
        inputs.iter().enumerate().find_map(|(i, input)| {
            if input
                .label
                .as_deref()
                .is_some_and(crate::issuance::has_label)
            {
                return None;
            }
            let value = self.draft.notes.get(&input.outpoint)?;
            (!value.is_empty() && !crate::issuance::valid_label(value)).then_some(Field::Note(i))
        })
    }

    pub(super) fn input<'a>(
        &self,
        root: &'a mut dyn Widget,
        key: Field,
    ) -> Option<&'a mut TextField> {
        crate::receive::find(root, *self.fields.get(&key)?)
    }
}

// Handled keystrokes stop at the focus owner. Forward them to the field so
// its committed edits can request layout even when the field was valid.
struct Editor {
    id: NodeId,
    field: TextField,
    size: Size,
    changed: Rc<Cell<bool>>,
}

pub(super) fn editor(field: TextField) -> impl Widget {
    let changed = Rc::new(Cell::new(false));
    let signal = changed.clone();
    Editor {
        id: NodeId::next(),
        field: field.on_change(move |_| signal.set(true)),
        size: Size::ZERO,
        changed,
    }
}

impl Widget for Editor {
    fn id(&self) -> NodeId {
        self.id
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.field.focus_stops()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.field.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(Rect::from_origin_size(Point::ZERO, self.size), &self.field);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let marked = self.field.has_preedit();
        self.changed.set(false);
        let rect = Rect::from_origin_size(Point::ZERO, self.size);
        let handled = cx.dispatch_child(rect, &mut self.field, ev);
        // A second mark can change which field owns the Finish hint.
        if self.changed.get() || (!marked && self.field.has_preedit()) {
            cx.request_layout(self);
        }
        handled
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.field)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.field]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.field]
    }
}
