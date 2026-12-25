use super::table_support::*;
use super::*;
use ofw_ui::widgets::table::Table;
use ofw_ui::Column;

pub(super) fn table() -> Table {
    let model = TestModel::generated(20, Default::default(), Default::default());
    Table::new(sample_columns(), Box::new(model))
}

fn scroll_rows(app: &mut App) {
    let t = table_of(app);
    let at = Point::new(40.0, t.header_height() + 20.0);
    wheel(app, at, t.row_height() * 8.0);
    assert!(table_of(app).scroll_offset() > 0.0);
    let _ = app.take_a11y_events();
}

/// S-048. Clicking an unsortable header and tabbing to it preserve the body offset.
#[test]
fn entering_the_header_keeps_the_vertical_position() {
    for keyboard in [true, false] {
        let mut app = make_app(table(), VIEWPORT, 1.0);
        scroll_rows(&mut app);
        let t = table_of(&app);
        let (offset, header) = (t.scroll_offset(), t.header_row_id());
        if keyboard {
            let _ = tab(&mut app, false);
        } else {
            let _ = click(&mut app, Point::new(DATE_WIDTH + 20.0, 10.0));
        }
        let active = node(&app, header).children[usize::from(!keyboard)];
        let events = [
            FocusChanged(header),
            ActiveDescendantChanged {
                container: header,
                active: Some(active),
            },
        ];
        check(&mut app, Some(header), &events);
        assert_eq!(table_of(&app).scroll_offset(), offset);
    }
}

/// S-049. Wheel after focus to exercise the full-body mark.
#[test]
fn wheeling_a_focused_body_keeps_the_fallback_border() {
    const NAVY: u32 = 0xFF10_2F3B;
    let mut app = make_app(table(), VIEWPORT, 1.0);
    focus_table_body(&mut app);
    let id = table_of(&app).id();
    let hh = table_of(&app).header_height() as u32;
    scroll_rows(&mut app);
    check(&mut app, Some(id), &[]);
    let canvas = app.render();
    assert_eq!(canvas.pixel(40, hh), NAVY);
    assert_eq!(canvas.pixel(40, hh + 1), NAVY);
    assert_eq!(canvas.pixel(40, VIEWPORT.h as u32 - 1), NAVY);
    assert_eq!(canvas.pixel(0, hh + 20), NAVY);
}

/// S-050. Header entry reveals the active column independently of vertical scroll.
#[test]
fn header_entry_reveals_the_active_column() {
    let lead = Button::new("Start");
    let start = lead.id();
    let t = wide();
    let header = t.header_row_id();
    let root = Column::new().push(lead).push_flex(1.0, t);
    let mut app = App::new(Box::new(root), Theme::light().with_text_scale(2.0));
    app.resize(Size::new(260.0, 200.0), 1.0);
    assert!(app.set_focus(Some(start)).0);
    let at = Point::new(60.0, node(&app, header).bounds.bottom() + 20.0);
    let dy = table_of(&app).row_height() * 5.0;
    wheel(&mut app, at, dy);
    let offset = table_of(&app).scroll_offset();
    assert!(offset > 0.0);
    let _ = app.handle(Event::Scroll {
        dx: 320.0,
        dy: 0.0,
        at,
    });
    let first = node(&app, header).children[0];
    assert!(node(&app, first).bounds.right() <= 0.0);
    let _ = app.take_a11y_events();
    let _ = tab(&mut app, false);
    entered(&mut app, start, header, first);
    assert_eq!(table_of(&app).scroll_offset(), offset);
    let n = node(&app, first);
    assert!(n.bounds.x >= n.clip.unwrap().x);
}

fn wide() -> Table {
    let mut columns = sample_columns();
    for c in &mut columns {
        c.min_width = 112.0;
    }
    let model = TestModel::generated(20, Default::default(), Default::default());
    Table::new(columns, Box::new(model)).scrollable_columns(0)
}
