//! The View menu owns the application text size shortcuts.
use ofw_mac::events::MOD_CMD;
use ofw_mac::menu::{default_menu_bar, MacMenuItem, MenuAction};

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
    for (name, key) in [("Bigger", "+"), ("Smaller", "-"), ("Actual Size", "0")] {
        assert!(items.iter().any(|item| matches!(item,
            MacMenuItem::Action{title,key_equivalent,modifier_mask,enabled:true,action:MenuAction::MenuBar(_),..}
            if title==name&&key_equivalent==key&&*modifier_mask==MOD_CMD
        )),"missing {name} in {items:?}");
    }
}
