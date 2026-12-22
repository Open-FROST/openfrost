//! Text size commands preserve the rest of the wallet theme.
use ofw_ui::{TextSizeAction::*, Theme};

#[test]
fn steps_remain_bounded_and_restore_exactly() {
    let mut theme = Theme::light().with_reduced_motion(true);
    let ink = theme.ink;
    for step in 1..=12 {
        theme = theme.with_text_size_action(Bigger);
        assert_eq!(theme.text_scale, (10 + step.min(10)) as f32 / 10.0);
    }
    for step in 1..=12 {
        theme = theme.with_text_size_action(Smaller);
        assert_eq!(theme.text_scale, (20 - step.min(10)) as f32 / 10.0);
    }
    assert!(theme.reduced_motion);
    assert_eq!(theme.ink, ink);
    let saved = theme.with_text_size_action(Restore(1.7));
    assert_eq!(saved.text_scale, 1.7);
    assert_eq!(saved.with_text_size_action(ActualSize).text_scale, 1.0);
    for (value, want) in [(f32::NAN, 1.0), (0.5, 1.0), (5.0, 2.0)] {
        assert_eq!(theme.with_text_size_action(Restore(value)).text_scale, want);
    }
}

#[test]
fn commands_step_from_the_nearest_limit_or_adjacent_tenth() {
    for (start, up, down) in [
        (0.8, 1.1, 1.0),
        (1.05, 1.1, 1.0),
        (1.99, 2.0, 1.9),
        (2.5, 2.0, 1.9),
    ] {
        let theme = Theme::light().with_text_scale(start);
        assert_eq!(theme.with_text_size_action(Bigger).text_scale, up);
        assert_eq!(theme.with_text_size_action(Smaller).text_scale, down);
    }
}

#[test]
fn invalid_public_scales_never_reach_the_mounted_theme() {
    use ofw_ui::{App, Button};
    for text_scale in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let invalid = Theme {
            text_scale,
            ..Theme::light()
        };
        let mut app = App::new(Box::new(Button::new("OK")), invalid);
        assert_eq!(app.theme().text_scale, 1.0);
        app.set_theme(invalid);
        assert_eq!(app.theme().text_scale, 1.0);
    }
}
