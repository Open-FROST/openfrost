use super::*;
use std::cell::Cell;
use std::rc::Rc;

pub const SHORT: Size = Size::new(220.0, 60.0);
pub const TALL: Size = Size::new(220.0, 380.0);

// A layer fills all available space. Give it a button-sized slot so the
// header can fit it beneath the balance when the window is tall.
type Refresh = (NodeId, NodeId, NodeId);

struct Action {
    id: NodeId,
    layer: MenuLayer,
    refresh: Rc<Cell<Option<Refresh>>>,
}

impl Widget for Action {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        const HEIGHT: f32 = 48.0;
        if let Some((old, live, stop)) = self.refresh.take() {
            let _ =
                self.layer
                    .open_at_with_focus("Ctx", command(), Point::ZERO, Some(old), Some(stop));
            let _ = self
                .layer
                .open_at("Ctx", command(), Point::ZERO, Some(live));
        }
        self.layer.layout(cx, Size::new(max.w, max.h.min(HEIGHT)))
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.layer)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.layer]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.layer]
    }
}

fn make(action: Action, bg: NodeId, ids: NodeIdMap) -> App {
    let header = Header::new("Treasury", (2, 3))
        .network(NetworkKind::Testnet4, false)
        .balance_sats(Some(2_099_999_999_998_000))
        .with_action(action);
    let root = Column::new()
        .push(header)
        .push(Button::new("Back").with_id(bg));
    let mut app = App::with_id_map(Box::new(root), Theme::light().with_text_scale(2.0), ids);
    app.resize(TALL, 1.0);
    app
}

pub fn screen_with_action() -> (App, NodeId, NodeId, NodeId) {
    let [id, act, menu, bg] = ids();
    let action = Action {
        id,
        layer: MenuLayer::new(Button::new("Send").with_id(act)).menu_id(menu),
        refresh: Rc::default(),
    };
    (make(action, bg, NodeIdMap::new()), act, menu, bg)
}

pub fn open(app: &mut App, act: NodeId, bg: NodeId) {
    update(app, |root: &mut Column| {
        let header = root.children_mut().remove(0);
        let action = cast::<Action>(header.children_mut().remove(0));
        let _ = action
            .layer
            .open_at_with_focus("Hdr", command(), Point::ZERO, Some(act), Some(bg));
    });
}

pub fn exposed(app: &App, removed: Option<NodeId>) -> Vec<A11yEvent> {
    let snap = app.a11y_snapshot();
    snap.nodes
        .iter()
        .filter(|n| n.states.contains(States::INACCESSIBLE) && Some(n.id) != removed)
        .map(|n| StateChanged(n.id))
        .collect()
}

#[test]
fn header_revealed_during_layout_settles_an_aliased_refresh_before_escape() {
    let [id, menu, bg] = ids();
    let mut map = NodeIdMap::new();
    let old = map.id_for_key(A11yKey::widget("send"));
    let refresh = Rc::default();
    let action = Action {
        id,
        layer: MenuLayer::new(Button::new("Send").with_id(old)).menu_id(menu),
        refresh: Rc::clone(&refresh),
    };
    let mut app = make(action, bg, map);
    app.resize(SHORT, 1.0);
    let live = app.id_for_key(A11yKey::widget("send"));
    assert_ne!(old, live);
    refresh.set(Some((old, live, bg)));
    app.resize(TALL, 1.0);
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    check(&mut app, Some(menu), &[]);
    let mut events = vec![Destroyed(menu), Destroyed(item)];
    events.extend(exposed(&app, None));
    events.push(FocusChanged(bg));
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check(&mut app, Some(bg), &events);
}

pub(super) fn with_dialog(dialog: Dialog) -> Header {
    Header::new("Treasury", (2, 3)).with_action(Action {
        id: NodeId::next(),
        layer: MenuLayer::new(dialog),
        refresh: Rc::default(),
    })
}

pub(super) fn close_dialog(h: &mut Header) {
    let action = cast::<Action>(h.children_mut().remove(0));
    let _ = cast::<Dialog>(action.layer.background_mut()).close();
}
