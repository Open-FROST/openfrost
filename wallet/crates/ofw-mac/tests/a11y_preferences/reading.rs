use super::*;
use ofw_ui::{Row, Size};

pub(super) fn mount_limits_scale() {
    for (scale, limit, command) in [(2.5, 2.0, CMD_BIGGER), (0.8, 1.0, CMD_SMALLER)] {
        let theme = Theme::light().with_text_scale(scale);
        let app = App::new(Box::new(Button::new("OK")), theme);
        let mut host = HeadlessA11y::new(app);
        let saved = std::rc::Rc::new(std::cell::Cell::new(false));
        let flag = saved.clone();
        host.on_text_scale_changed(move |_| flag.set(true));
        assert_eq!(host.with_app(|a| a.theme().text_scale), limit);
        choose(&mut host, command);
        assert!(!saved.get());
        assert_eq!(host.with_app(|a| a.theme().text_scale), limit);
    }
}

pub(super) fn rail_leaves_table_visible() {
    let table = NodeId::next();
    let rail = SideRail::new(vec![RailItem::new("Coins")]);
    let rows = crate::common::a11y_text_mock::make_thousand_row_table(table);
    let root = Row::new().push(rail).push_flex(1.0, rows);
    let mut app = App::new(Box::new(root), Theme::light());
    let size = Size::new(360.0, 300.0);
    app.resize(size, 1.0);
    let _ = app.set_focus(Some(table));
    let mut host = HeadlessA11y::new(app);
    let (element, row) = select_row(&host, table);
    for step in 1..=10 {
        choose(&mut host, CMD_BIGGER);
        host.sync();
        host.with_app(|app| {
            assert_eq!(app.theme().text_scale, (10 + step) as f32 / 10.0);
            assert_eq!(app.focus(), Some(table));
            let snap = app.a11y_snapshot();
            let bounds = snap.node(table).unwrap().bounds;
            assert!(bounds.w >= size.w / 3.0 && bounds.right() <= size.w);
        });
        assert_eq!(host.element(table), element);
        assert_eq!(
            read_array(msg_id(element, c"accessibilitySelectedRows")),
            vec![row]
        );
    }
}

pub(super) fn posts_after_frame() {
    let app = App::new(Box::new(Button::new("Confirm payment")), Theme::light());
    let mut host = HeadlessA11y::new(app);
    let _ = host.take_posted_notifications();
    choose(&mut host, CMD_BIGGER);
    choose(&mut host, CMD_ACTUAL_SIZE);
    assert!(host.take_posted_notifications().is_empty());
    choose(&mut host, CMD_BIGGER);
    assert!(host.take_posted_notifications().is_empty());
    host.with_app(|app| {
        app.render();
    });
    host.sync();
    let posts = host.take_posted_notifications();
    assert_eq!(posts.iter().filter(|&&p| p == "AXLayoutChanged").count(), 1);
}
