#![forbid(unsafe_code)]

use std::any::Any;

use ofw_ui::{
    A11yAction, A11yKey, Announcement, App, AppEffect, Assurance, Button, Column,
    ColumnWidthDialog, Dialog, Event, Key, Menu, MenuEntry, MenuLayer, MenuSpec, Mods, NodeId,
    NodeIdMap, RailItem, Row, SecureTextField, SideRail, SignerInfo, SignerTile, SignerTileState,
    SignerTransport, Size, Theme,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn has_announcement(effects: &[AppEffect], needle: &str) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, AppEffect::Announce(a) if a.text.contains(needle)))
}

fn key(k: Key) -> Event {
    Event::Key {
        key: k,
        mods: Mods::NONE,
        down: true,
    }
}

fn sample_signer() -> SignerInfo {
    SignerInfo {
        slot: 1,
        nickname: "Desk".into(),
        manufacturer: "OpenFROST".into(),
        device_id_short: "ab01..ef01".into(),
        assurance: Assurance::Standard,
        transport: SignerTransport::Usb,
        state: SignerTileState::Ready,
        selected: false,
    }
}

#[test]
fn side_rail_and_signer_tile_callbacks_accept_caller_checked_effects() {
    let mut ids = NodeIdMap::new();
    let (rid, i1, cid) = (id(&mut ids, "r"), id(&mut ids, "r1"), id(&mut ids, "c1"));
    let rail = SideRail::new(vec![
        RailItem::new("Tx").with_id(id(&mut ids, "r0")),
        RailItem::new("Send").with_id(i1),
    ])
    .with_id(rid)
    .on_select(|rail, idx, cx| cx.announce(rail, Announcement::polite(format!("nav:{idx}"))));
    let tile = SignerTile::new(sample_signer())
        .with_id(id(&mut ids, "t1"))
        .check_id(cid)
        .on_toggle(|w, on, cx| cx.announce(w, Announcement::polite(format!("tog:{on}"))));
    let root = Row::new().push(rail).push_flex(1.0, tile);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(480.0, 260.0), 1.0);
    let (_, fx1) = app.perform_a11y(i1, A11yAction::Press, None);
    assert!(has_announcement(&fx1, "nav:1"));
    let (_, fx2) = app.perform_a11y(cid, A11yAction::Toggle, None);
    assert!(has_announcement(&fx2, "tog:true"));
}

#[test]
fn dialog_and_menu_callbacks_accept_caller_checked_effects() {
    let mut ids = NodeIdMap::new();
    let (sh, mid) = (id(&mut ids, "sh"), id(&mut ids, "m"));
    let spec = MenuSpec {
        items: vec![MenuEntry::Item {
            id: 7,
            title: "Copy".into(),
            key: None,
            enabled: true,
        }],
    };
    let menu = Menu::new("Act", spec)
        .with_id(mid)
        .on_command(|m, out, cx| {
            cx.announce(m, Announcement::polite(format!("cmd:{}", out.command_id)))
        });
    let mut dlg = Dialog::new(Button::new("BG"), menu)
        .sheet_id(sh)
        .title("Test")
        .on_cancel(|w, cx| cx.announce(w, Announcement::polite("cancelled")));
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(480.0, 260.0), 1.0);
    let _ = app.set_focus(Some(mid));
    let fx_cmd = app.handle(key(Key::Enter));
    assert!(has_announcement(&fx_cmd, "cmd:7"));
    let (_, fx_cancel) = app.perform_a11y(sh, A11yAction::Cancel, None);
    assert!(has_announcement(&fx_cancel, "cancelled"));
}

#[test]
fn column_width_callbacks_accept_caller_checked_effects_on_enter_apply_and_cancel() {
    let mut ids = NodeIdMap::new();
    let (fid, ok, cx_id) = (id(&mut ids, "f"), id(&mut ids, "ok"), id(&mut ids, "cx"));
    let cw = ColumnWidthDialog::new("Amount", 140.0)
        .field_id(fid)
        .confirm_id(ok)
        .cancel_id(cx_id)
        .on_confirm(|w, px, cx| cx.announce(w, Announcement::polite(format!("w:{px}"))))
        .on_cancel(|w, cx| cx.announce(w, Announcement::polite("cw-cancel")));
    let mut app = App::with_id_map(Box::new(cw), Theme::light(), ids);
    app.resize(Size::new(360.0, 180.0), 1.0);
    let _ = app.set_focus(Some(fid));
    assert!(has_announcement(&app.handle(key(Key::Enter)), "w:140"));
    let (_, fx_ok) = app.perform_a11y(ok, A11yAction::Press, None);
    assert!(has_announcement(&fx_ok, "w:140"));
    let (_, fx_cx) = app.perform_a11y(cx_id, A11yAction::Press, None);
    assert!(has_announcement(&fx_cx, "cw-cancel"));
}

#[test]
fn dialog_with_secure_field_wipes_text_and_paste_when_heading_focused() {
    let mut ids = NodeIdMap::new();
    let (hd, pw) = (id(&mut ids, "hd"), id(&mut ids, "pw"));
    let body = Column::new().push(
        SecureTextField::new(32)
            .with_id(pw)
            .with_name("Device password"),
    );
    let mut dlg = Dialog::new(Button::new("BG"), body)
        .heading_id(hd)
        .title("Unlock")
        .focus_heading_first(true);
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(480.0, 260.0), 1.0);
    let _ = app.set_focus(Some(hd));
    let mut ev_text = Event::Text("secret-pass".into());
    let _ = app.handle_event_mut(&mut ev_text);
    assert_eq!(ev_text, Event::Text(String::new()));
    let mut ev_paste = Event::Paste("pasted-pass".into());
    let _ = app.handle_event_mut(&mut ev_paste);
    assert_eq!(ev_paste, Event::Paste(String::new()));
}

#[test]
fn redundant_close_on_dialog_and_menu_layer_preserves_live_focus() {
    let mut ids = NodeIdMap::new();
    let b1 = id(&mut ids, "b1");
    let dlg = Dialog::new(Button::new("Keep").with_id(b1), Button::new("Inner"));
    let layer = MenuLayer::new(dlg);
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(420.0, 220.0), 1.0);
    let _ = app.set_focus(Some(b1));
    let _ = app.update_root(|root, _| {
        let ml = (root as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap();
        assert_eq!(ml.close(), None);
        let d = (ml.background_mut() as &mut dyn Any)
            .downcast_mut::<Dialog>()
            .unwrap();
        assert_eq!(d.close(), None);
    });
    assert_eq!(app.focus(), Some(b1));
}

fn rail_menu() -> (App, NodeId, AppEffect) {
    use ofw_ui::{Padding, Point};

    let mut ids = NodeIdMap::new();
    let (rid, item) = (id(&mut ids, "rail"), id(&mut ids, "send"));
    let at = Point::new(4.0, 6.0);
    let spec = MenuSpec {
        items: vec![MenuEntry::Separator],
    };
    let menu = spec.clone();
    let rail = SideRail::new(vec![
        RailItem::new("Home"),
        RailItem::new("Send").with_id(item),
    ])
    .with_id(rid)
    .on_select(move |r, _, cx| cx.show_menu(r, menu.clone(), at));
    let root = Column::new().padding(Padding::all(20.0)).push(rail);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(440.0, 280.0), 1.0);
    let expected = AppEffect::ShowMenu {
        opener: Some(rid),
        spec,
        at: at.offset(20.0, 20.0),
    };
    (app, item, expected)
}

#[test]
fn rail_item_press_places_the_menu_at_the_same_point_as_a_click() {
    use ofw_ui::MouseButton;

    let (mut app, item, expected) = rail_menu();
    let row = app.a11y_snapshot().node(item).unwrap().bounds;
    let pointer = app.handle(Event::MouseDown {
        at: row.origin().offset(1.0, 1.0),
        button: MouseButton::Left,
        clicks: 1,
        mods: Mods::NONE,
    });
    assert!(pointer.contains(&expected));
    let (_, effects) = app.perform_a11y(item, A11yAction::Press, None);
    assert!(effects.contains(&expected), "{effects:?}");
}

fn popup(padding: f32) -> App {
    use ofw_ui::{Padding, Point};
    let spec = MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "More".into(),
            key: None,
            enabled: true,
        }],
    };
    let mut layer = MenuLayer::new(Button::new("Behind"));
    *layer.menu_mut() = Menu::new("Popup", spec.clone()).on_command(|menu, _, cx| {
        let next = MenuSpec {
            items: vec![MenuEntry::Separator],
        };
        cx.show_menu(menu, next, Point::new(4.0, 6.0));
    });
    let _ = layer.open_at("Popup", spec, Point::new(100.0, 80.0), None);
    if padding == 0.0 {
        return App::new(Box::new(layer), Theme::light());
    }
    let inner = Column::new()
        .padding(Padding::all(padding))
        .push_flex(1.0, layer);
    let root = Row::new()
        .padding(Padding::all(padding))
        .push_flex(1.0, inner);
    App::new(Box::new(root), Theme::light())
}

fn callback_at(padding: f32, press: bool) -> ofw_ui::Point {
    let mut app = popup(padding);
    app.resize(Size::new(600.0, 400.0), 1.0);
    let snap = app.a11y_snapshot();
    let item = snap.nodes.iter().find(|n| n.name == "More").unwrap();
    let effects = if press {
        app.perform_a11y(item.id, A11yAction::Press, None).1
    } else {
        app.handle(Event::MouseDown {
            at: item.bounds.origin().offset(2.0, 2.0),
            button: ofw_ui::MouseButton::Left,
            clicks: 1,
            mods: Mods::NONE,
        })
    };
    effects
        .into_iter()
        .find_map(|effect| match effect {
            AppEffect::ShowMenu { at, .. } => Some(at),
            _ => None,
        })
        .expect("command opened menu")
}

#[test]
fn root_popup_uses_the_layer_origin_for_press_and_click() {
    let pointer = callback_at(0.0, false);
    assert_eq!(pointer, ofw_ui::Point::new(4.0, 6.0));
    assert_eq!(callback_at(0.0, true), pointer);
}

#[test]
fn nested_popup_counts_both_insets_once_for_press_and_click() {
    let pointer = callback_at(10.0, false);
    assert_eq!(pointer, ofw_ui::Point::new(24.0, 26.0));
    assert_eq!(callback_at(10.0, true), pointer);
}

#[test]
fn keyboard_popup_command_uses_the_same_placement_as_a_click() {
    for padding in [0.0, 10.0] {
        let mut app = popup(padding);
        app.resize(Size::new(600.0, 400.0), 1.0);
        let effects = app.handle(key(Key::Enter));
        let at = effects.into_iter().find_map(|effect| match effect {
            AppEffect::ShowMenu { at, .. } => Some(at),
            _ => None,
        });
        assert_eq!(at, Some(callback_at(padding, false)));
    }
}
