#![forbid(unsafe_code)]

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};

use ofw_ui::{
    A11yEvent, Announcement, App, AppEffect, BackendStatus, Event, Mods, Point, Size, StatusBar,
    Theme,
};

fn syncing(current_height: u64) -> BackendStatus {
    BackendStatus::Syncing {
        name: "Core".into(),
        current_height,
        target_height: 200,
    }
}

fn app_after_recovery() -> App {
    let mut app = App::new(Box::new(StatusBar::new(syncing(100))), Theme::light());
    let _ = app.take_a11y_events();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.update_root(|root, _| {
            let bar = (root as &mut dyn Any).downcast_mut::<StatusBar>().unwrap();
            bar.set_backend(syncing(101));
            panic!("interrupted update");
        });
    }));
    assert!(result.is_err());
    app.republish();
    app.resize(Size::new(640.0, 48.0), 1.0);
    app
}

fn mouse_move(app: &mut App) -> Vec<AppEffect> {
    app.handle(Event::MouseMove {
        at: Point::new(2.0, 2.0),
        mods: Mods::NONE,
    })
}

#[test]
fn republished_progress_reaches_the_next_effect_drain_once() {
    let mut app = app_after_recovery();
    let announcement = Announcement::polite("Block 101 of 200");
    let event = A11yEvent::Announcement(announcement.clone());
    assert_eq!(
        app.take_a11y_events()
            .iter()
            .filter(|e| **e == event)
            .count(),
        1
    );
    let effect = AppEffect::Announce(announcement);
    assert!(mouse_move(&mut app).contains(&effect));
    assert!(!mouse_move(&mut app).contains(&effect));
    assert!(!app.take_a11y_events().contains(&event));
}

#[test]
fn superseded_or_removed_progress_does_not_replay() {
    for backend in [
        syncing(102),
        BackendStatus::Offline {
            name: "Core".into(),
        },
    ] {
        let mut app = app_after_recovery();
        let effects = app.update_root(|root, _| {
            let bar = (root as &mut dyn Any).downcast_mut::<StatusBar>().unwrap();
            bar.set_backend(backend);
        });
        let stale = AppEffect::Announce(Announcement::polite("Block 101 of 200"));
        assert!(!effects.contains(&stale));
        assert!(!mouse_move(&mut app).contains(&stale));
    }
}
