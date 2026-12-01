use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use signer_pi::screen::frame::{Frame, WIDTH};

fn dot(frame: &mut Frame, x: i32, y: i32) {
    frame
        .draw_iter([Pixel(Point::new(x, y), Rgb565::WHITE)])
        .unwrap();
}

/// Only the rows that changed go to the display.
#[test]
fn changed_rows_spans_every_change() {
    let before = Frame::default();
    assert_eq!(before.changed_rows(&before.clone()), None);
    let mut after = before.clone();
    dot(&mut after, 3, 10);
    dot(&mut after, 200, 50);
    assert_eq!(after.changed_rows(&before), Some(10..=50));
    assert_eq!(after.rows(10..=10).len(), WIDTH as usize);
    assert_eq!(after.rows(10..=10)[3], Rgb565::WHITE);
}

#[test]
fn drawing_off_the_edge_is_clipped() {
    let mut frame = Frame::default();
    dot(&mut frame, -1, 5);
    dot(&mut frame, 240, 5);
    dot(&mut frame, 5, 240);
    assert_eq!(frame, Frame::default());
    let big = Rectangle::new(Point::new(-10, 230), Size::new(400, 40));
    big.into_styled(PrimitiveStyle::with_fill(Rgb565::RED))
        .draw(&mut frame)
        .unwrap();
    assert_eq!(frame.pixel(0, 239), Rgb565::RED);
    assert_eq!(frame.pixel(239, 230), Rgb565::RED);
    assert_eq!(frame.pixel(0, 229), Rgb565::BLACK);
}
