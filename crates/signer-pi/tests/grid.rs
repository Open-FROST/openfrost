use signer_pi::entry::grid::step;
use signer_pi::input::Button::{Down, Left, Press, Right, Up};

/// Ten cells, four wide:
///
/// ```text
/// 0 1 2 3
/// 4 5 6 7
/// 8 9
/// ```
#[test]
fn moves_and_wraps_at_every_edge() {
    assert_eq!(step(0, 10, 4, Right), 1);
    assert_eq!(step(9, 10, 4, Right), 0);
    assert_eq!(step(0, 10, 4, Left), 9);
    assert_eq!(step(1, 10, 4, Down), 5);
    assert_eq!(step(5, 10, 4, Down), 9);
    assert_eq!(step(9, 10, 4, Down), 1);
    assert_eq!(step(6, 10, 4, Down), 2, "nothing under 6: back to the top");
    assert_eq!(step(1, 10, 4, Up), 9);
    assert_eq!(
        step(2, 10, 4, Up),
        6,
        "nothing under 6: the row above the short one"
    );
    assert_eq!(step(5, 10, 4, Press), 5);
}

#[test]
fn a_list_is_a_grid_one_wide() {
    assert_eq!(step(0, 3, 1, Down), 1);
    assert_eq!(step(2, 3, 1, Down), 0);
    assert_eq!(step(0, 3, 1, Up), 2);
}
