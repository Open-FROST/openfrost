#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{msg_bool, msg_id, msg_selector_allowed, read_array};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_ui::{App, Event, Key, Mods, NodeId, RailItem, SideRail, Theme};

    fn step(host: &mut HeadlessA11y, key: Key) {
        host.dispatch_event(Event::Key {
            key,
            mods: Mods::NONE,
            down: true,
        });
        // Drive the bridge publish that the next native frame would run.
        host.sync();
    }

    fn rail_reports_the_open_page_separately_from_the_highlight() {
        let [rail, coins, signers] = [(); 3].map(|_| NodeId::next());
        let items = vec![
            RailItem::new("Coins").with_id(coins),
            RailItem::new("Signers").with_id(signers),
        ];
        let mut app = App::new(Box::new(SideRail::new(items).with_id(rail)), Theme::light());
        let _ = app.set_focus(Some(rail));
        let mut host = HeadlessA11y::new(app);
        let _ = host.take_posted_notifications();
        step(&mut host, Key::Down);
        assert_eq!(
            host.with_app(|a| a.a11y_snapshot().active_descendant),
            Some(signers)
        );
        assert!(!host
            .take_posted_notifications()
            .contains(&"AXSelectedChildrenChanged"));
        selected(&host, rail, coins, signers);
        step(&mut host, Key::Enter);
        selected(&host, rail, signers, coins);
        assert_eq!(
            host.take_posted_notifications()
                .iter()
                .filter(|&&p| p == "AXSelectedChildrenChanged")
                .count(),
            1
        );
    }

    fn selected(host: &HeadlessA11y, rail: NodeId, current: NodeId, other: NodeId) {
        let (group, on, off) = (
            host.element(rail),
            host.element(current),
            host.element(other),
        );
        assert!(msg_selector_allowed(
            group,
            c"accessibilitySelectedChildren"
        ));
        assert_eq!(
            read_array(msg_id(group, c"accessibilitySelectedChildren")),
            vec![on]
        );
        for button in [on, off] {
            assert!(msg_selector_allowed(button, c"isAccessibilitySelected"));
            assert_eq!(msg_bool(button, c"isAccessibilitySelected"), button == on);
        }
    }

    use super::common::a11y_objc::{sel, Id, Sel};
    use ofw_mac::menu::{MenuAction, CMD_ACTUAL_SIZE, CMD_BIGGER, CMD_SMALLER};

    fn choose(host: &mut HeadlessA11y, id: u32) {
        // SAFETY: A null event represents a menu click without a key equivalent.
        unsafe { host.choose_menu_item(std::ptr::null_mut(), MenuAction::MenuBar(id)) };
    }

    fn select_row(host: &HeadlessA11y, table: NodeId) -> (Id, Id) {
        let element = host.element(table);
        let row = read_array(msg_id(element, c"accessibilityRows"))[0];
        assert!(msg_bool(row, c"accessibilityPerformPick"));
        (element, row)
    }

    fn text_commands_preserve_focus_and_selection_and_save_changes() {
        let table = NodeId::next();
        let root = super::common::a11y_text_mock::make_thousand_row_table(table);
        let theme = Theme::light().with_reduced_motion(true);
        let theme = theme.with_text_scale(1.3);
        let mut app = App::new(Box::new(root), theme);
        let _ = app.set_focus(Some(table));
        let mut host = HeadlessA11y::new(app);
        let (element, row) = select_row(&host, table);
        let values = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let saved = values.clone();
        host.on_text_scale_changed(move |v| saved.borrow_mut().push(v));
        for (cmd, scale) in [
            (CMD_BIGGER, 1.4),
            (CMD_SMALLER, 1.3),
            (CMD_ACTUAL_SIZE, 1.0),
            (CMD_SMALLER, 1.0),
        ] {
            choose(&mut host, cmd);
            host.with_app(|a| {
                assert_eq!(a.focus(), Some(table));
                assert_eq!(*a.theme(), theme.with_text_scale(scale));
            });
            assert_eq!(
                read_array(msg_id(element, c"accessibilitySelectedRows")),
                vec![row]
            );
        }
        assert_eq!(*values.borrow(), [1.4, 1.3, 1.0]);
    }

    extern "C" {
        static NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification: Id;
        fn objc_getClass(name: *const std::ffi::c_char) -> Id;
        fn objc_msgSend();
    }

    fn post_display_options(workspace: Id) {
        let center = msg_id(workspace, c"notificationCenter");
        // SAFETY: The live workspace center accepts a notification name and a sender.
        unsafe {
            let post: extern "C" fn(Id, Sel, Id, Id) =
                std::mem::transmute(objc_msgSend as *const ());
            post(
                center,
                sel(c"postNotificationName:object:"),
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                workspace,
            );
        }
    }

    fn workspace_motion_is_read_at_start_and_on_display_changes() {
        // SAFETY: NSWorkspace is an AppKit class with a sharedWorkspace class method.
        let class = unsafe { objc_getClass(c"NSWorkspace".as_ptr()) };
        let workspace = msg_id(class, c"sharedWorkspace");
        let reduced = msg_bool(workspace, c"accessibilityDisplayShouldReduceMotion");
        let table = NodeId::next();
        let root = super::common::a11y_text_mock::make_thousand_row_table(table);
        let theme = Theme::light()
            .with_text_scale(1.7)
            .with_reduced_motion(!reduced);
        let mut app = App::new(Box::new(root), theme);
        let _ = app.set_focus(Some(table));
        let mut host = HeadlessA11y::new_with_workspace_motion(app);
        assert_eq!(host.with_app(|a| a.theme().reduced_motion), reduced);
        let (element, row) = select_row(&host, table);
        host.with_app(|a| a.set_theme(theme));
        post_display_options(workspace);
        host.with_app(|a| {
            assert_eq!(a.focus(), Some(table));
            assert_eq!(*a.theme(), theme.with_reduced_motion(reduced));
        });
        assert_eq!(
            read_array(msg_id(element, c"accessibilitySelectedRows")),
            vec![row]
        );
        host.teardown();
        host.with_app(|a| a.set_theme(theme));
        post_display_options(workspace);
        assert_eq!(host.with_app(|a| *a.theme()), theme);
    }

    use super::common::a11y_objc::msg_str;
    use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
    use ofw_ui::{Button, Role, TextField};

    const RAW: &str = "A\u{202e}B [LF] \n";
    const SPEECH: &str = "A right-to-left override B left square bracket LF] line feed";

    fn speak_button_name_and_title() {
        let id = NodeId::next();
        let button = Button::new(RAW).with_id(id);
        let host = HeadlessA11y::new(App::new(Box::new(button), Theme::light()));
        for selector in [c"accessibilityLabel", c"accessibilityTitle"] {
            assert_eq!(msg_str(host.element(id), selector).as_deref(), Some(SPEECH));
        }
    }

    struct Fixture;
    impl TableModel for Fixture {
        fn rows(&self) -> usize {
            1
        }
        fn revision(&self) -> u64 {
            1
        }
        fn row_key(&self, _: usize) -> u64 {
            1
        }
        fn cell(&self, _: usize, _: usize) -> String {
            RAW.into()
        }
        fn sort(&mut self, _: usize, _: bool) {}
    }

    fn speak_table_cell_value() {
        let col = Column {
            title: "Memo".into(),
            width: 180.0,
            min_width: 60.0,
            align: Align::Left,
            sortable: false,
        };
        let table = Table::new(vec![col], Box::new(Fixture));
        let app = App::new(Box::new(table), Theme::light());
        let cell = app
            .a11y_snapshot()
            .nodes
            .iter()
            .find(|n| n.role == Role::Cell)
            .unwrap()
            .id;
        let host = HeadlessA11y::new(app);
        assert_eq!(
            msg_str(host.element(cell), c"accessibilityValue").as_deref(),
            Some(SPEECH)
        );
    }

    fn speak_field_hint_but_keep_literal_editable_text() {
        let id = NodeId::next();
        let field = TextField::new()
            .with_id(id)
            .placeholder(RAW)
            .with_value("[LF]");
        let host = HeadlessA11y::new(App::new(Box::new(field), Theme::light()));
        let element = host.element(id);
        assert_eq!(
            msg_str(element, c"accessibilityValue").as_deref(),
            Some("[LF]")
        );
        assert_eq!(
            msg_str(element, c"accessibilityHelp").as_deref(),
            Some(SPEECH)
        );
    }

    fn mount_limits_scale_before_the_first_command() {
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

    pub fn run() {
        run_main_thread_tests(&[
            (
                "mount_limits_scale",
                mount_limits_scale_before_the_first_command,
            ),
            ("speak_button_name_and_title", speak_button_name_and_title),
            ("speak_table_cell_value", speak_table_cell_value),
            (
                "speak_field_hint_but_keep_literal_editable_text",
                speak_field_hint_but_keep_literal_editable_text,
            ),
            (
                "text_commands_preserve_focus_and_selection_and_save_changes",
                text_commands_preserve_focus_and_selection_and_save_changes,
            ),
            (
                "workspace_motion_is_read_at_start_and_on_display_changes",
                workspace_motion_is_read_at_start_and_on_display_changes,
            ),
            (
                "rail_reports_the_open_page_separately_from_the_highlight",
                rail_reports_the_open_page_separately_from_the_highlight,
            ),
        ]);
    }
}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}
