use ofw_qr::qr::{EcLevel, QrCode, QUIET_ZONE};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Color, Event, EventCx, Handled,
    LayoutCx, NodeId, PaintCx, Point, Rect, Role, Size, TextInfo, TextStyle, Widget,
};

// Leave space for full-height controls even under the three-line header.
const MAX_SIDE: f32 = 200.0;
const WHITE: Color = Color::hex(0xffffff);
const BLACK: Color = Color::hex(0);
const GROUP: usize = 4;
const LINE: usize = GROUP * 4;
const PREFIX: usize = 10;
const SUFFIX: usize = 8;

// Only fixed ASCII signet strings reach this short preview.
pub(crate) fn short(address: &str) -> String {
    format!(
        "{}…{}",
        &address[..PREFIX],
        &address[address.len() - SUFFIX..]
    )
}

pub(crate) fn groups(address: &str) -> String {
    let mut result = String::new();
    for (i, c) in address.chars().enumerate() {
        if i > 0 && i % GROUP == 0 {
            result.push(' ');
        }
        result.push(c);
    }
    result
}

pub(crate) struct Symbol {
    id: NodeId,
    code: QrCode,
    name: String,
    module: f32,
    size: Size,
}

impl Symbol {
    pub fn encode(uri: &str, address: &str) -> Option<Self> {
        let code = QrCode::encode(uri.as_bytes(), EcLevel::M, 1).ok()?;
        Some(Self {
            id: NodeId::next(),
            code,
            name: format!("Payment QR code for {}", short(address)),
            module: 0.0,
            size: Size::ZERO,
        })
    }
}

impl Widget for Symbol {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let count = (self.code.size() + 2 * QUIET_ZONE) as f32;
        // At large text sizes the first action shares a short viewport with the code.
        const COMPACT_SIDE: f32 = 140.0;
        let side = if crate::receive::stack(cx.theme()) {
            COMPACT_SIDE
        } else {
            MAX_SIDE
        };
        let available = side.min(max.w).min(max.h);
        // A whole number of physical pixels keeps the edges sharp at every scale.
        let pixels = (available * cx.scale() / count).floor();
        self.module = pixels / cx.scale();
        self.size = Size::new(count * self.module, count * self.module);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        if self.size.is_empty() || !cx.shows_whole(Rect::from_origin_size(Point::ZERO, self.size)) {
            return;
        }
        cx.fill_rect(Rect::from_origin_size(Point::ZERO, self.size), WHITE);
        let step = self.module;
        for y in 0..self.code.size() {
            for x in 0..self.code.size() {
                if self.code.is_dark(x, y) {
                    let left = (x + QUIET_ZONE) as f32 * step;
                    let top = (y + QUIET_ZONE) as f32 * step;
                    cx.fill_rect(Rect::new(left, top, step, step), BLACK);
                }
            }
        }
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if self.size.is_empty() {
            return None;
        }
        let node = A11yNode::new(self.id, Role::Image, &self.name, b.bounds(self.size));
        Some(b.add_leaf(node))
    }

    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// Keep character offsets in the original string even across visual group gaps.
pub(crate) struct ReceivingAddress {
    id: NodeId,
    value: String,
    name: &'static str,
    cells: Vec<Rect>,
    size: Size,
}

impl ReceivingAddress {
    pub fn lookup(value: &str) -> Self {
        Self {
            name: "Address",
            ..Self::new(value)
        }
    }
    pub fn new(value: &str) -> Self {
        Self {
            id: NodeId::next(),
            value: value.into(),
            name: "Receiving address",
            cells: Vec::new(),
            size: Size::ZERO,
        }
    }
}

impl Widget for ReceivingAddress {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let width = self
            .value
            .as_bytes()
            .iter()
            .map(|&c| {
                cx.measure_line(&char::from(c).to_string(), TextStyle::Mono)
                    .w
            })
            .fold(0.0, f32::max);
        let height = cx.line_height(TextStyle::Mono);
        self.cells.clear();
        for i in 0..self.value.len() {
            let col = i % LINE;
            let x = (col + col / GROUP) as f32 * width;
            let y = (i / LINE) as f32 * height;
            self.cells.push(Rect::new(x, y, width, height));
        }
        let w = (LINE + LINE / GROUP - 1) as f32 * width;
        let h = self.value.len().div_ceil(LINE) as f32 * height;
        self.size = if self.value.is_ascii() && w <= max.w && h <= max.h {
            Size::new(w, h)
        } else {
            Size::ZERO
        };
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        for (i, cell) in self.cells.iter().enumerate() {
            cx.draw_text(
                &self.value[i..i + 1],
                cell.origin(),
                TextStyle::Mono,
                cx.theme().ink,
            );
        }
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if self.size.is_empty() {
            return None;
        }
        let mut node = A11yNode::new(self.id, Role::Text, self.name, b.bounds(self.size));
        node.states.insert(ofw_ui::States::READ_ONLY);
        node.value = Some(A11yValue::Text(self.value.clone().into()));
        node.text = Some(TextInfo {
            value: self.value.clone(),
            char_bounds: self.cells.iter().map(|c| c.translate(b.origin())).collect(),
            ..TextInfo::default()
        });
        Some(b.add_leaf(node))
    }

    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[cfg(test)]
#[path = "glyph_tests.rs"]
mod glyph_tests;
