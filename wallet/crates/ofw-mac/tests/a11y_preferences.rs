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

    pub fn run() {
        run_main_thread_tests(&[(
            "rail_reports_the_open_page_separately_from_the_highlight",
            rail_reports_the_open_page_separately_from_the_highlight,
        )]);
    }
}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}
