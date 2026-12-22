//! Minimal text field widget for integration tests.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Actions, Event, EventCx, Handled,
    LayoutCx, NodeId, PaintCx, Rect, Role, Size, States, TextInfo, Widget,
};

pub struct TestField {
    id: NodeId,
    name: String,
    pref: Size,
    size: Size,
    text: String,
    caret: usize,
    selection: (usize, usize),
    marked: Option<(usize, usize)>,
    read_only: bool,
}

impl TestField {
    pub fn new(id: NodeId, name: &str, pref: Size) -> TestField {
        TestField {
            id,
            name: name.to_string(),
            pref,
            size: Size::ZERO,
            text: String::new(),
            caret: 0,
            selection: (0, 0),
            marked: None,
            read_only: false,
        }
    }

    pub fn read_only(mut self, initial: &str) -> TestField {
        self.text = initial.to_string();
        self.read_only = true;
        self
    }

    fn apply_range_edit(&mut self, range: (usize, usize), insert: &str) -> A11yResult {
        let len = self.text.chars().count();
        if self.read_only || range.0 > range.1 || range.1 > len {
            return A11yResult::Rejected;
        }
        let prefix: String = self.text.chars().take(range.0).collect();
        let suffix: String = self.text.chars().skip(range.1).collect();
        self.text = format!("{prefix}{insert}{suffix}");
        self.caret = range.0 + insert.chars().count();
        self.selection = (self.caret, self.caret);
        A11yResult::Handled
    }

    fn set_selection(&mut self, start: usize, end: usize) -> A11yResult {
        if start > end || end > self.text.chars().count() {
            return A11yResult::Rejected;
        }
        self.selection = (start, end);
        self.caret = end;
        A11yResult::Handled
    }

    fn handle_ime(&mut self, text: &str, caret: usize) {
        let start = self.caret;
        let _ = self.apply_range_edit((start, start), text);
        self.marked = Some((start, start + text.chars().count()));
        self.caret = start + caret.min(text.chars().count());
        self.selection = (self.caret, self.caret);
    }
}

impl Widget for TestField {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(self.pref.w.min(max.w), self.pref.h.min(max.h));
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.fill_rect(
            Rect::new(0.0, 0.0, self.size.w, self.size.h),
            cx.theme().surface,
        );
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Text(s) | Event::Paste(s) => {
                let _ = self.apply_range_edit((self.caret, self.caret), s);
            }
            Event::ImePreedit { text, caret } => self.handle_ime(text, *caret),
            Event::ImeCommit(text) => {
                let range = self.marked.take().unwrap_or((self.caret, self.caret));
                let _ = self.apply_range_edit(range, text);
            }
            Event::ImeReplace { range, text } => {
                self.marked = None;
                let _ = self.apply_range_edit(*range, text);
            }
            _ => return Handled::No,
        }
        cx.request_redraw(self);
        Handled::Yes
    }

    fn focusable(&self) -> bool {
        true
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            &self.name,
            builder.bounds(self.size),
        );
        node.states = States::FOCUSABLE;
        node.states.set(States::EDITABLE, !self.read_only);
        node.states.set(States::READ_ONLY, self.read_only);
        node.actions = Actions {
            focus: true,
            set_text: !self.read_only,
            ..Actions::default()
        };
        node.value = Some(A11yValue::Text(self.text.clone().into()));
        node.text = Some(TextInfo {
            value: self.text.clone(),
            selection: self.selection,
            caret: self.caret,
            marked_range: self.marked,
            attributes: Vec::new(),
            char_bounds: Vec::new(),
        });
        Some(builder.add_leaf(node))
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        match action {
            A11yAction::Focus => A11yResult::Handled,
            A11yAction::SetText => match value {
                Some(A11yValue::Text(s)) => {
                    self.apply_range_edit((0, self.text.chars().count()), &s)
                }
                _ => A11yResult::Rejected,
            },
            A11yAction::InsertText { at, text } => self.apply_range_edit((at, at), &text),
            A11yAction::ReplaceText { range, text } => self.apply_range_edit(range, &text),
            A11yAction::DeleteText { range } => self.apply_range_edit(range, ""),
            A11yAction::SetCaret(pos) => self.set_selection(pos, pos),
            A11yAction::SetSelection(a, b) => self.set_selection(a, b),
            _ => A11yResult::Unsupported,
        }
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
