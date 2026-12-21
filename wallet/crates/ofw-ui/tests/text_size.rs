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
