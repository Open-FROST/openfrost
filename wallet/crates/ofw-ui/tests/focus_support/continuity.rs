use super::*;

fn hover(app: &mut App) {
    let _ = app.handle(Event::MouseMove {
        at: Point::new(20.0, 20.0),
        mods: Mods::NONE,
    });
}

fn named_clear(app: &mut App, opener: NodeId) -> [NodeId; 2] {
    update(app, |p: &mut MenuLayer| {
        let _ = p.open_at_with_focus("Ctx", command(), Point::ZERO, Some(opener), None);
    });
    let menu = get::<MenuLayer>(app.root()).menu().id();
    let _ = app.take_a11y_events();
    check(app, Some(menu), &[]);
    [menu, named(app, "Run")]
}

/// S-031. Only a plain screen accepts a named clear.
#[test]
fn named_clear_on_a_plain_screen() {
    let [bg] = ids();
    let mut app = screen(MenuLayer::new(buttons(&[bg])));
    assert!(app.set_focus(Some(bg)).0);
    let [menu, item] = named_clear(&mut app, bg);
    let root = app.a11y_snapshot().root;
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check(&mut app, None, &closed(menu, item, &[bg], root));
}

/// S-031. The dialog may already have taken entry when the popup opens.
#[test]
fn named_clear_yields_to_a_dialog() {
    for initialized in [true, false] {
        let nodes @ [sheet, heading, ok] = ids();
        let mut d = dialog(Column::new(), sheet, heading, &[ok]);
        if initialized {
            let _ = d.open_from(None);
        }
        let mut app = screen(MenuLayer::new(d));
        check(&mut app, initialized.then_some(ok), &[]);
        let [menu, item] = named_clear(&mut app, ok);
        if initialized {
            assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
            check(&mut app, Some(ok), &closed(menu, item, &nodes, ok));
        } else {
            update(&mut app, |p: &mut MenuLayer| {
                let _ = p.close();
                let _ = cast::<Dialog>(p.background_mut()).open_from(None);
            });
            let mut events = vec![Destroyed(menu), Destroyed(item)];
            events.extend(nodes.map(Created));
            events.push(FocusChanged(ok));
            check(&mut app, Some(ok), &events);
        }
        hover(&mut app);
        check(&mut app, Some(ok), &[]);
        let d = get::<Dialog>(get::<MenuLayer>(app.root()).background());
        assert_eq!(d.scroll_offset(), 0.0);
    }
}

/// S-032. A lower valid return takes priority over a higher clear.
#[test]
fn dialog_return_precedes_popup_clear() {
    let [bg, sheet, heading, ok] = ids();
    let mut d = dialog(buttons(&[bg]), sheet, heading, &[ok]);
    let _ = d.open_from(Some(bg));
    let mut app = screen(MenuLayer::new(d));
    let [menu, item] = named_clear(&mut app, ok);
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.close();
        let _ = cast::<Dialog>(p.background_mut()).close();
    });
    let mut events = [sheet, heading, ok, menu, item].map(Destroyed).to_vec();
    events.extend([StateChanged(bg), FocusChanged(bg)]);
    check(&mut app, Some(bg), &events);
}

fn disable(d: &mut Dialog, i: usize) {
    cast::<Button>(d.content_mut().children_mut()[i]).set_disabled(true);
}

fn long_sheet(sheet: NodeId, heading: NodeId, stops: [NodeId; 3]) -> Dialog {
    let mut content = buttons(&stops);
    for _ in 0..12 {
        content = content.push(Label::new("Details"));
    }
    let mut d = Dialog::new(Column::new(), content)
        .sheet_id(sheet)
        .heading_id(heading)
        .focus_heading_first(true);
    let _ = d.open_from(None);
    d
}

/// S-033. First advance, then wrap, then fall back to the heading.
#[test]
fn losing_controls_keeps_the_next_visible_stop() {
    let [sheet, heading, a, b, c] = ids();
    let d = long_sheet(sheet, heading, [a, b, c]);
    let mut app = screen(d);
    app.resize(Size::new(400.0, 260.0), 1.0);
    for id in [a, b] {
        let _ = tab(&mut app, false);
        assert_eq!(app.focus(), Some(id));
    }
    let _ = app.handle(Event::Scroll {
        at: Point::new(200.0, 130.0),
        dx: 0.0,
        dy: 24.0,
    });
    let offset = get::<Dialog>(app.root()).scroll_offset();
    assert!(offset > 0.0);
    let _ = app.take_a11y_events();
    for (i, lost, next) in [(1, b, c), (2, c, a), (0, a, heading)] {
        update(&mut app, |d| disable(d, i));
        check(
            &mut app,
            Some(next),
            &[StateChanged(lost), FocusChanged(next)],
        );
        if next != heading {
            assert_eq!(get::<Dialog>(app.root()).scroll_offset(), offset);
        }
    }
}

/// S-034. An initialized sheet can lose every stop and later regain its entry.
#[test]
fn an_empty_order_recovers_at_entry() {
    let [sheet, heading, ok] = ids();
    let mut d = dialog(Column::new(), sheet, heading, &[ok]).focus_heading_first(true);
    let _ = d.open_from(None);
    let mut app = screen(Host::new(vec![Box::new(d)]));
    let _ = tab(&mut app, false);
    check(
        &mut app,
        Some(ok),
        &[StateChanged(heading), FocusChanged(ok)],
    );
    let root = app.a11y_snapshot().root;
    for blocked in [true, false] {
        update(&mut app, |h: &mut Host| {
            h.stops = if blocked { vec![heading] } else { vec![] };
            let content = h.child::<Dialog>(0).content_mut();
            cast::<Button>(content.children_mut()[0]).set_disabled(blocked);
        });
        let target = (!blocked).then_some(heading);
        let events = [StateChanged(ok), FocusChanged(target.unwrap_or(root))];
        check(&mut app, target, &events);
    }
    let h = get::<Host>(app.root());
    assert_eq!(get::<Dialog>(&*h.children[0]).scroll_offset(), 0.0);
}

fn tall(nodes: [NodeId; 3]) -> App {
    let [sheet, heading, ok] = nodes;
    let mut d = dialog(lock(), sheet, heading, &[ok])
        .focus_heading_first(true)
        .description("Details ".repeat(60));
    let _ = d.open_from(None);
    let mut app = App::new(
        Box::new(MenuLayer::new(d)),
        Theme::light().with_text_scale(2.0),
    );
    app.resize(Size::new(400.0, 220.0), 1.0);
    let _ = tab(&mut app, false);
    assert_eq!(app.focus(), Some(ok));
    assert!(get::<Dialog>(get::<MenuLayer>(app.root()).background()).scroll_offset() > 0.0);
    let _ = app.take_a11y_events();
    app
}

fn duplicate(p: &mut MenuLayer, armed: bool) {
    let d = cast::<Dialog>(p.background_mut());
    cast::<Lock>(d.background_mut()).armed = armed;
}

fn unlock(app: &mut App, nodes: [NodeId; 4], heading: NodeId) {
    update(app, |p| duplicate(p, true));
    assert!(app.is_locked());
    let mut events = nodes.map(Destroyed).to_vec();
    events.push(FocusChanged(app.a11y_snapshot().root));
    check(app, None, &events);
    app.release_destroyed_a11y(&nodes);
    update(app, |p| duplicate(p, false));
    let mut events = nodes.map(Created).to_vec();
    events.push(FocusChanged(heading));
    check(app, Some(heading), &events);
}

/// S-035. A cover or lock interrupts continuity even if the opening survives.
#[test]
fn reentry_starts_at_the_heading() {
    for locked in [false, true] {
        let nodes @ [_, heading, _] = ids();
        let mut app = tall(nodes);
        let desc = app.a11y_snapshot().node(nodes[0]).unwrap().children[1];
        let nodes = [nodes[0], heading, desc, nodes[2]];
        if locked {
            unlock(&mut app, nodes, heading);
        } else {
            update(&mut app, |p: &mut MenuLayer| {
                let _ = p.open_at("Top", command(), Point::ZERO, None);
            });
            let menu = app.focus().unwrap();
            let item = named(&app, "Run");
            let _ = app.take_a11y_events();
            let _ = press(&mut app, Key::Escape);
            check(
                &mut app,
                Some(heading),
                &closed(menu, item, &nodes, heading),
            );
        }
        let d = get::<Dialog>(get::<MenuLayer>(app.root()).background());
        assert_eq!(d.scroll_offset(), 0.0);
    }
}

/// S-036. Changing heading policy or withdrawing a fallback offers the first control.
#[test]
fn withdrawn_heading_uses_the_entry_control() {
    for first in [true, false] {
        let [heading, ok] = ids();
        let b = Button::new("OK").with_id(ok).disabled(!first);
        let mut d = Dialog::new(Column::new(), b)
            .title("Updated")
            .heading_id(heading)
            .focus_heading_first(first);
        let _ = d.open_from(None);
        let mut app = screen(d);
        check(&mut app, Some(heading), &[]);
        update(&mut app, |d: &mut Dialog| {
            d.set_header(DialogKind::Standard, "Updated", "", false);
            cast::<Button>(d.content_mut()).set_disabled(false);
        });
        let mut events = vec![StateChanged(heading)];
        if !first {
            events.push(StateChanged(ok));
        }
        events.push(FocusChanged(ok));
        check(&mut app, Some(ok), &events);
        assert_eq!(get::<Dialog>(app.root()).scroll_offset(), 0.0);
    }
}

fn signer([group, check, qr]: [NodeId; 3], state: SignerTileState) -> SignerTile {
    SignerTile::new(SignerInfo {
        slot: 1,
        nickname: "One".into(),
        manufacturer: "Example".into(),
        device_id_short: "1234".into(),
        assurance: Assurance::Standard,
        transport: SignerTransport::Qr,
        state,
        selected: false,
    })
    .with_id(group)
    .check_id(check)
    .action_button_id(qr)
}

/// S-038. Background state can remove the action the user was on.
#[test]
fn waiting_signer_returns_to_its_checkbox() {
    let nodes @ [group, toggle, qr] = ids();
    let mut d = Dialog::new(Column::new(), signer(nodes, SignerTileState::ShowQr))
        .focus_heading_first(true);
    let _ = d.open_from(None);
    let mut app = screen(d);
    let _ = tab(&mut app, false);
    let _ = tab(&mut app, false);
    assert_eq!(app.focus(), Some(qr));
    let status = app.a11y_snapshot().node(group).unwrap().children[2];
    let _ = app.take_a11y_events();
    update(&mut app, |d: &mut Dialog| {
        *cast::<SignerTile>(d.content_mut()) = signer(nodes, SignerTileState::Waiting);
    });
    check(
        &mut app,
        Some(toggle),
        &[
            Destroyed(qr),
            ValueChanged(group),
            ValueChanged(status),
            FocusChanged(toggle),
        ],
    );
}
