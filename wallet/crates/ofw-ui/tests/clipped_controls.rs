#![forbid(unsafe_code)]

//! A control inside a non-scrolling chrome container keeps its actions only while the container
//! shows all of it. A control cut by the container's edge loses its actions, its place in the
//! focus order and pointer hits until it fits again.

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yKey, App, Assurance, Button, Event, Header, Mods, MouseButton, NodeId, NodeIdMap, Point,
    Rect, SignerInfo, SignerTile, SignerTileState, SignerTransport, Size, States, Theme,
};

const WIDTH: f32 = 360.0;
const TALL: f32 = 400.0;

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn click(app: &mut App, at: Point) {
    for down in [true, false] {
        let ev = if down {
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                clicks: 1,
                mods: Mods::NONE,
            }
        } else {
            Event::MouseUp {
                at,
                button: MouseButton::Left,
                mods: Mods::NONE,
            }
        };
        let _ = app.handle(ev);
    }
}

/// `assert_cut_control_is_inert` cuts the window through the middle of `control` and checks that
/// it offers no action, takes no focus and ignores a click on its visible half.
fn assert_cut_control_is_inert(app: &mut App, control: NodeId, pressed: &Cell<u32>) {
    app.resize(Size::new(WIDTH, TALL), 1.0);
    let whole: Rect = app.a11y_snapshot().node(control).unwrap().bounds;
    let cut = (whole.y + whole.h * 0.5).floor();
    app.resize(Size::new(WIDTH, cut), 1.0);
    let snap = app.a11y_snapshot();
    let inert = snap.node(control).is_none_or(|n| {
        let acts = &n.actions;
        !n.states.contains(States::FOCUSABLE) && !acts.press && !acts.toggle && !acts.focus
    });
    assert!(inert, "cut control keeps its actions");
    assert!(!app.set_focus(Some(control)).0, "cut control takes focus");
    click(app, Point::new(whole.x + whole.w * 0.5, whole.y + 2.0));
    assert_eq!(pressed.get(), 0, "cut control took a click");
}

fn counting_button(label: &str, at: NodeId, pressed: &Rc<Cell<u32>>) -> Button {
    let count = Rc::clone(pressed);
    Button::new(label)
        .with_id(at)
        .on_press(move |_, _| count.set(count.get() + 1))
}

#[test]
fn header_action_cut_by_the_header_edge_is_inert() {
    let mut ids = NodeIdMap::new();
    let act = id(&mut ids, "act");
    let pressed = Rc::new(Cell::new(0));
    let hdr = Header::new("Treasury", (2, 3)).with_action(counting_button("Send", act, &pressed));
    let mut app = App::with_id_map(Box::new(hdr), Theme::light().with_text_scale(2.0), ids);
    assert_cut_control_is_inert(&mut app, act, &pressed);
}

fn tile_info() -> SignerInfo {
    SignerInfo {
        slot: 1,
        nickname: "Desk".into(),
        manufacturer: "OpenFROST".into(),
        device_id_short: "ab01..ef01".into(),
        assurance: Assurance::Strong,
        transport: SignerTransport::Qr,
        state: SignerTileState::ShowQr,
        selected: false,
    }
}

#[test]
fn signer_tile_controls_cut_by_the_tile_edge_are_inert() {
    let mut ids = NodeIdMap::new();
    let (check, act) = (id(&mut ids, "check"), id(&mut ids, "qr"));
    let (pressed, toggled) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let count = Rc::clone(&pressed);
    let flips = Rc::clone(&toggled);
    let tile = SignerTile::new(tile_info())
        .check_id(check)
        .action_button_id(act)
        .on_action(move |_, _| count.set(count.get() + 1))
        .on_toggle(move |_, _, _| flips.set(flips.get() + 1));
    let mut app = App::with_id_map(Box::new(tile), Theme::light().with_text_scale(2.0), ids);
    assert_cut_control_is_inert(&mut app, act, &pressed);
    assert_cut_control_is_inert(&mut app, check, &toggled);
}
