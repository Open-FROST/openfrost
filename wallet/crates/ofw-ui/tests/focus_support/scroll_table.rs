use super::table_support::*;
use super::*;
use ofw_ui::widgets::table::Table;
use ofw_ui::{Column, MouseButton, Role, SortDirection};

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

/// S-048. Only body entry brings row zero back and replaces the virtual cells.
#[test]
fn body_entry_reveals_row_zero() {
    let mut app = make_app(table(), VIEWPORT, 1.0);
    let body = table_of(&app).id();
    let header = table_of(&app).header_row_id();
    let row = row_node_at(&app.a11y_snapshot(), 0).id;
    scroll_rows(&mut app);
    let offset = table_of(&app).scroll_offset();
    let _ = tab(&mut app, false);
    let column = node(&app, header).children[0];
    let events = [
        FocusChanged(header),
        ActiveDescendantChanged {
            container: header,
            active: Some(column),
        },
    ];
    check(&mut app, Some(header), &events);
    assert_eq!(table_of(&app).scroll_offset(), offset);
    let old = node(&app, row);
    assert!(old.bounds.bottom() <= old.clip.unwrap().y);
    assert!(row_node_at(&app.a11y_snapshot(), 1).children.is_empty());
    let mut events: Vec<_> = other_cells(&app).into_iter().map(Destroyed).collect();
    let _ = tab(&mut app, false);
    assert_eq!(table_of(&app).scroll_offset(), 0.0);
    events.extend(other_cells(&app).into_iter().map(Created));
    check_body_entry(&mut app, header, body, row, events);
}

// The active row keeps its cells while offscreen. The two visible ranges are disjoint.
fn other_cells(app: &App) -> Vec<NodeId> {
    let snap = app.a11y_snapshot();
    let cells: Vec<_> = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::Cell && n.table_info.unwrap().row != Some(0))
        .map(|n| n.id)
        .collect();
    assert!(!cells.is_empty());
    cells
}

fn check_body_entry(
    app: &mut App,
    header: NodeId,
    body: NodeId,
    row: NodeId,
    mut events: Vec<ofw_ui::A11yEvent>,
) {
    events.extend([
        StateChanged(header),
        FocusChanged(body),
        ActiveDescendantChanged {
            container: body,
            active: Some(row),
        },
    ]);
    check(app, Some(body), &events);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.active_descendant, Some(row));
    let first = row_node_at(&snap, 0);
    assert_eq!(first.id, row);
    assert_eq!(first.children.len(), sample_columns().len());
    assert_eq!(row_node_at(&snap, 1).children.len(), first.children.len());
    assert!(row_node_at(&snap, 9).children.is_empty());
    let clip = first.clip.unwrap();
    assert_eq!(clip.y, table_of(app).header_height());
    assert!(first.bounds.x >= clip.x && first.bounds.right() <= clip.right());
    visible(app, row);
}

#[test]
fn clicking_a_visible_row_keeps_the_wheel_position() {
    let mut app = make_app(table(), VIEWPORT, 1.0);
    scroll_rows(&mut app);
    let offset = table_of(&app).scroll_offset();
    let row = row_node_at(&app.a11y_snapshot(), 9).clone();
    let at = Point::new(40.0, row.bounds.y + row.bounds.h * 0.5);
    assert_eq!(click(&mut app, at), Handled::Yes);
    let _ = app.handle(mouse_up(at, MouseButton::Left));
    assert_eq!(app.focus(), Some(table_of(&app).id()));
    assert_eq!(app.a11y_snapshot().active_descendant, Some(row.id));
    assert_eq!(table_of(&app).selected(), vec![9]);
    assert_eq!(table_of(&app).scroll_offset(), offset);
    visible(&app, row.id);
}

#[test]
fn background_layout_and_model_refresh_keep_the_focused_body_scrolled() {
    let mut app = make_app(table(), VIEWPORT, 1.0);
    focus_table_body(&mut app);
    let body = table_of(&app).id();
    let row = row_node_at(&app.a11y_snapshot(), 0).id;
    scroll_rows(&mut app);
    let offset = table_of(&app).scroll_offset();
    let _ = app.update_root(|_, _| {});
    check(&mut app, Some(body), &[]);
    assert_eq!(table_of(&app).scroll_offset(), offset);
    with_table(&mut app, |t| t.model_mut().sort(0, true));
    assert_eq!(table_of(&app).scroll_offset(), offset);
    assert_eq!(app.focus(), Some(body));
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    assert_eq!(snap.active_descendant, Some(row));
    assert_eq!(row_node_at(&snap, 19).id, row);
    assert!(app
        .take_a11y_events()
        .iter()
        .all(|e| !matches!(e, FocusChanged(_) | ActiveDescendantChanged { .. })));
}

#[test]
fn sorting_keeps_a_wheel_position_that_hid_the_active_row() {
    for layout in [false, true] {
        let mut app = make_app(table().relayout_on_input(layout), VIEWPORT, 1.0);
        focus_table_body(&mut app);
        let row = row_node_at(&app.a11y_snapshot(), 0).id;
        scroll_rows(&mut app);
        let offset = table_of(&app).scroll_offset();
        click_header(&mut app, 40.0);
        let t = table_of(&app);
        assert_eq!(t.sort_state(), Some((0, SortDirection::Ascending)));
        assert_eq!(app.focus(), Some(t.header_row_id()));
        assert_eq!(row_node_at(&app.a11y_snapshot(), 19).id, row);
        assert_eq!(t.scroll_offset(), offset);
        let _ = app.update_root(|_, _| {});
        assert_eq!(table_of(&app).scroll_offset(), offset);
        let _ = tab(&mut app, false);
        assert_eq!(app.a11y_snapshot().active_descendant, Some(row));
        visible(&app, row);
    }
}

#[test]
fn sorting_through_accessibility_keeps_focus_and_the_wheel_position() {
    let mut app = make_app(table(), VIEWPORT, 1.0);
    focus_table_body(&mut app);
    let body = table_of(&app).id();
    let header = table_of(&app).header_row_id();
    let column = node(&app, header).children[0];
    let row = row_node_at(&app.a11y_snapshot(), 0).id;
    scroll_rows(&mut app);
    let offset = table_of(&app).scroll_offset();
    action(&mut app, column, A11yAction::Press);
    assert_eq!(app.focus(), Some(body));
    assert_eq!(table_of(&app).scroll_offset(), offset);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    assert_eq!(snap.active_descendant, Some(row));
    assert_eq!(row_node_at(&snap, 19).id, row);
    assert!(node(&app, row).bounds.y >= VIEWPORT.h);
    action(&mut app, header, A11yAction::Focus);
    assert_eq!(table_of(&app).scroll_offset(), offset);
    action(&mut app, body, A11yAction::Focus);
    assert_eq!(app.focus(), Some(body));
    visible(&app, row);
}

#[test]
fn a_status_message_has_no_active_row_to_reveal() {
    let mut app = make_app(table(), VIEWPORT, 1.0);
    scroll_rows(&mut app);
    let offset = table_of(&app).scroll_offset();
    with_table(&mut app, |t| t.set_status(Some("Waiting".into())));
    focus_table_body(&mut app);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    assert_eq!(snap.focus, Some(table_of(&app).id()));
    assert_eq!(snap.active_descendant, None);
    assert_eq!(table_of(&app).scroll_offset(), offset);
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
