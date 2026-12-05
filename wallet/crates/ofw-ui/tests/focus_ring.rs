mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::TestButton;
use ofw_ui::{App, Column, Event, Key, Mods, NodeId, Padding, Size, Theme};

const NAVY: u32 = 0xFF10_2F3B;
const WHITE: u32 = 0xFFFF_FFFF;
const BUTTON: u32 = 0xFFF6_F8F9;

#[test]
fn focus_ring_bands_stay_crisp_and_outside_the_control_at_1_5x() {
    let col = Column::new()
        .padding(Padding::all(10.0))
        .push(TestButton::new(
            NodeId::next(),
            "Sign",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ));
    let mut app = App::new(Box::new(col), Theme::light());
    app.resize(Size::new(140.0, 80.0), 1.5);
    app.handle(Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    });
    let canvas = app.render();
    // The button covers device pixels 15 to 134 across and 15 to 62 down. Each band runs between
    // the rounded device edges of the rectangles around it, so no band is a partial pixel.
    let across: Vec<u32> = (10..=16)
        .chain(133..=141)
        .map(|x| canvas.pixel(x, 40))
        .collect();
    let down: Vec<u32> = (10..=16)
        .chain(61..=69)
        .map(|y| canvas.pixel(75, y))
        .collect();
    let expected = vec![
        WHITE, NAVY, NAVY, NAVY, WHITE, BUTTON, BUTTON, BUTTON, BUTTON, WHITE, WHITE, NAVY, NAVY,
        NAVY, WHITE, WHITE,
    ];
    assert_eq!(across, expected);
    assert_eq!(down, expected);
}
