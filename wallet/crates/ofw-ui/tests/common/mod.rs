//! Shared test widgets for `ofw-ui` integration tests.

#![allow(dead_code, unused_imports)]

pub mod box_widget;
pub mod button;
pub mod event_widgets;
pub mod field;
pub mod focus_widgets;
pub mod list;
pub mod modal;
pub mod modal_card;
pub mod pinger;
pub mod probe;
pub mod validating;

pub use box_widget::TestBox;
pub use button::TestButton;
pub use event_widgets::{BackgroundComposite, ComboAndNanWidget, ImeCancelField, ReparentWidget};
pub use field::TestField;
pub use focus_widgets::{
    GhostFocusable, MenuKeyWidget, NonFocusableClaimant, PermissiveDisabled, UnlockButton,
};
pub use list::{CompositeList, EscHandler};
pub use modal::ModalOverlay;
pub use modal_card::ModalCard;
pub use pinger::Pinger;
pub use probe::PointerProbe;
pub use validating::ValidatingField;
