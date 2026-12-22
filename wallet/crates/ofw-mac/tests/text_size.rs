//! The View menu owns the application text size shortcuts.
use ofw_mac::events::MOD_CMD;
use ofw_mac::menu::{
    default_menu_bar, MacMenuItem, MenuAction, CMD_ACTUAL_SIZE, CMD_BIGGER, CMD_SMALLER,
};

#[test]
fn view_contains_all_three_standard_text_size_commands() {
    let menus = default_menu_bar("Wallet");
    let items = menus
        .iter()
        .find_map(|menu| match menu {
            MacMenuItem::Submenu { title, items } if title == "View" => Some(items),
            _ => None,
        })
        .unwrap();
    for (name, key, command) in [
        ("Bigger", "+", CMD_BIGGER),
        ("Bigger", "=", CMD_BIGGER),
        ("Smaller", "-", CMD_SMALLER),
        ("Actual Size", "0", CMD_ACTUAL_SIZE),
    ] {
        assert!(items.iter().any(|item| matches!(item,
            MacMenuItem::Action{title,key_equivalent,modifier_mask,enabled:true,action:MenuAction::MenuBar(id),..}
            if title == name && key_equivalent == key && *modifier_mask == MOD_CMD && *id == command
        )),"missing {name} in {items:?}");
    }
}
