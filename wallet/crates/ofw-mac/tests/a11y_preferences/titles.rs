use super::*;
use ofw_mac::menu::MacMenuItem;
use ofw_ui::Size;

const TITLE: &str = "Wallet\u{202e}A [LF]\u{200b}";
const VISIBLE: &str = "Wallet◊A [LF]◊";
const SPOKEN: &str = "Wallet right-to-left override A left square bracket LF] zero width space";

fn check_title(obj: Id) {
    assert_eq!(msg_str(obj, c"title").as_deref(), Some(VISIBLE));
    assert_eq!(msg_str(obj, c"accessibilityTitle").as_deref(), Some(SPOKEN));
    assert_eq!(msg_str(obj, c"accessibilityLabel").as_deref(), Some(SPOKEN));
}

pub(super) fn window_title() {
    HeadlessA11y::with_native_window(TITLE, Size::new(360.0, 200.0), check_title);
}

pub(super) fn menu_titles() {
    let entry = MacMenuItem::Action {
        title: TITLE.into(),
        key_equivalent: String::new(),
        modifier_mask: 0,
        enabled: true,
        checked: false,
        action: MenuAction::Context(1),
    };
    let menu = MacMenuItem::Submenu {
        title: TITLE.into(),
        items: vec![entry],
    };
    HeadlessA11y::with_native_menu(&[menu], |root| {
        let holder = read_array(msg_id(root, c"itemArray"))[0];
        let sub = msg_id(holder, c"submenu");
        check_title(holder);
        check_title(sub);
        check_title(read_array(msg_id(sub, c"itemArray"))[0]);
    });
}

pub(super) fn bigger_keys() {
    use crate::common::a11y_objc::msg_bool_1_id;
    use crate::common::ns_keys::{key_down_event, KeyCap};
    use ofw_mac::events::{MOD_CMD, MOD_SHIFT};
    const ANSI_EQUAL: u16 = 24;
    let mut host = HeadlessA11y::new(App::new(Box::new(Button::new("OK")), Theme::light()));
    let bar = ofw_mac::menu::default_menu_bar("Wallet");
    HeadlessA11y::with_native_menu(view_items(&bar), |menu| {
        check_visible_item(menu);
        for (chars, flags, scale) in [("=", MOD_CMD, 1.1), ("+", MOD_CMD | MOD_SHIFT, 1.2)] {
            let key = KeyCap {
                code: ANSI_EQUAL,
                chars,
                flags,
            };
            let event = key_down_event(key, false);
            assert!(
                msg_bool_1_id(menu, c"performKeyEquivalent:", event),
                "{chars}"
            );
            assert_eq!(host.with_app(|app| app.theme().text_scale), scale);
        }
    });
}

fn view_items(bar: &[MacMenuItem]) -> &[MacMenuItem] {
    bar.iter()
        .find_map(|menu| match menu {
            MacMenuItem::Submenu { title, items } if title == "View" => Some(items),
            _ => None,
        })
        .unwrap()
}

fn check_visible_item(menu: Id) {
    let items = read_array(msg_id(menu, c"itemArray"));
    let visible = items
        .into_iter()
        .filter(|&item| !msg_bool(item, c"isHidden"));
    let bigger = visible.filter(|&item| msg_str(item, c"title").as_deref() == Some("Bigger"));
    assert_eq!(bigger.count(), 1);
}
