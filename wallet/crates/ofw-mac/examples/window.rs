//! Minimal example window showing coloured boxes and one focusable text box through `ofw-mac`.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Actions, App, Color, Cursor, Event,
    EventCx, Handled, Key, LayoutCx, MenuEntry, MenuSpec, MouseButton, NodeId, Padding, PaintCx,
    Point, Rect, Role, Row, Size, States, TextInfo, TextStyle, Theme, Widget,
};

const MIN_WIDTH: f32 = 480.0;
const MIN_HEIGHT: f32 = 240.0;
const BOX_SIDE: f32 = 88.0;
const FIELD_WIDTH: f32 = 240.0;
const FIELD_HEIGHT: f32 = 48.0;
const CTX_COPY: u32 = 1;
const CTX_CLEAR: u32 = 2;

const RADIUS: f32 = 4.0;

struct Swatch {
    id: NodeId,
    color: Color,
    size: Size,
}

impl Swatch {
    fn new(color: Color) -> Swatch {
        Swatch {
            id: NodeId::next(),
            color,
            size: Size::ZERO,
        }
    }
}

impl Widget for Swatch {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(BOX_SIDE.min(max.w), BOX_SIDE.min(max.h));
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.fill_rounded_rect(
            Rect::new(0.0, 0.0, self.size.w, self.size.h),
            RADIUS,
            self.color,
        );
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, _builder: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(
        &mut self,
        _id: NodeId,
        _action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct FocusBox {
    id: NodeId,
    size: Size,
    text: String,
    preedit: String,
    presses: u32,
}

impl FocusBox {
    fn new() -> FocusBox {
        FocusBox {
            id: NodeId::next(),
            size: Size::ZERO,
            text: String::new(),
            preedit: String::new(),
            presses: 0,
        }
    }

    fn display_text(&self) -> String {
        if self.text.is_empty() && self.preedit.is_empty() {
            format!("Focus me ({})", self.presses)
        } else {
            ofw_ui::display_safe(&format!("{}{}", self.text, self.preedit), usize::MAX)
        }
    }

    fn handle_key(&mut self, cx: &mut EventCx, key: Key, mods: ofw_ui::Mods) -> Handled {
        match key {
            Key::Backspace => {
                self.text.pop();
            }
            Key::Enter | Key::Space if !mods.any() => self.presses = self.presses.saturating_add(1),
            Key::Char('c') if mods.cmd => cx.set_clipboard(self, self.display_text()),
            _ => return Handled::No,
        }
        cx.request_redraw(self);
        Handled::Yes
    }

    fn handle_mouse(&mut self, cx: &mut EventCx, at: Point, button: MouseButton) -> Handled {
        let hit = Rect::new(0.0, 0.0, self.size.w, self.size.h).contains(at);
        if !hit {
            return Handled::No;
        }
        cx.request_focus(self, Some(self.id));
        match button {
            MouseButton::Left => self.presses = self.presses.saturating_add(1),
            MouseButton::Right => cx.show_menu(self, context_menu(), at),
            MouseButton::Middle => {}
        }
        cx.request_redraw(self);
        Handled::Yes
    }

    fn handle_text(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Text(text) | Event::Paste(text) => self.text.push_str(text),
            Event::MenuCommand(CTX_COPY) => cx.set_clipboard(self, self.display_text()),
            Event::MenuCommand(CTX_CLEAR) => self.text.clear(),
            Event::ImePreedit { text, .. } => self.preedit = text.clone(),
            Event::ImeCommit(text) => {
                self.preedit.clear();
                self.text.push_str(text);
            }
            Event::ImeReplace { range, text } => {
                let pre: String = self.text.chars().take(range.0).collect();
                let suf: String = self.text.chars().skip(range.1).collect();
                self.preedit.clear();
                self.text = format!("{pre}{text}{suf}");
            }
            _ => return Handled::No,
        }
        cx.request_redraw(self);
        Handled::Yes
    }
}

fn context_menu() -> MenuSpec {
    MenuSpec {
        items: vec![
            MenuEntry::Item {
                id: CTX_COPY,
                title: "Copy".into(),
                key: None,
                enabled: true,
            },
            MenuEntry::Item {
                id: CTX_CLEAR,
                title: "Clear".into(),
                key: None,
                enabled: true,
            },
        ],
    }
}

impl Widget for FocusBox {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(FIELD_WIDTH.min(max.w), FIELD_HEIGHT.min(max.h));
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        let bounds = Rect::new(0.0, 0.0, self.size.w, self.size.h);
        cx.fill_rounded_rect(bounds, RADIUS, cx.theme().surface_alt);
        cx.stroke_rect(bounds, 1.0, cx.theme().ink);
        cx.draw_text(
            &self.display_text(),
            Point::new(10.0, 14.0),
            TextStyle::Body,
            cx.theme().ink,
        );
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::MouseDown { at, button, .. } => self.handle_mouse(cx, *at, *button),
            Event::MouseMove { at, .. } => {
                let inside = Rect::new(0.0, 0.0, self.size.w, self.size.h).contains(*at);
                let cursor = if inside {
                    Cursor::Text
                } else {
                    Cursor::Default
                };
                cx.set_cursor(self, cursor);
                Handled::No
            }
            Event::Key {
                key,
                mods,
                down: true,
            } => self.handle_key(cx, *key, *mods),
            _ => self.handle_text(cx, ev),
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "Sample input",
            builder.bounds(self.size),
        );
        let value = ofw_ui::display_safe(&format!("{}{}", self.text, self.preedit), usize::MAX);
        let len = value.chars().count();
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.actions = Actions {
            focus: true,
            ..Actions::default()
        };
        node.value = Some(A11yValue::Text(value.clone().into()));
        node.text = Some(TextInfo {
            value,
            selection: (len, len),
            caret: len,
            marked_range: (!self.preedit.is_empty()).then_some((self.text.chars().count(), len)),
            attributes: Vec::new(),
            char_bounds: Vec::new(),
        });
        Some(builder.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.id && action == A11yAction::Focus {
            A11yResult::Handled
        } else {
            A11yResult::Unsupported
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn main() {
    let theme = Theme::light();
    let root = Row::new()
        .padding(Padding::all(24.0))
        .gap(16.0)
        .push(Swatch::new(theme.rail))
        .push(Swatch::new(theme.accent))
        .push(Swatch::new(theme.ok))
        .push(Swatch::new(theme.wait))
        .push(FocusBox::new());
    let app = App::new(Box::new(root), theme);
    ofw_mac::run(app, "OpenFROST Wallet", Size::new(MIN_WIDTH, MIN_HEIGHT));
}
