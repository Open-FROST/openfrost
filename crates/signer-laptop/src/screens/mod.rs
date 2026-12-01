//! These modules draw the window's screens. Each draws into a [`Ui`] and reports the user's
//! action. The state a screen acts on lives with its caller, so each screen can be tested on its
//! own.

pub mod backup;
pub mod home;
pub mod password;
pub mod prompt;

use crate::text::inert;
use eframe::egui::{self, Id, Label, RichText, Ui};
use signer_core::ui::Answer;
use std::time::Duration;

/// How long a prompt is up before its buttons work, so a click or a key press meant for whatever
/// was there before can't answer it.
pub const ARM_DELAY: Duration = Duration::from_millis(600);
/// The height kept for a prompt's buttons below its scrolling content.
const BUTTON_ROW: f32 = 48.0;
const GAP: f32 = 8.0;

/// A `Reply` is the user's action on one of the session's screens.
#[derive(Debug, PartialEq)]
pub enum Reply {
    /// The user answered the prompt.
    Answer(Answer),
    /// The user closed a screen that only told them something.
    Close,
}

/// A prompt: its title, its content in a scroll area, and its buttons pinned below.
fn layout<R>(
    ui: &mut Ui,
    title: &str,
    body: impl FnOnce(&mut Ui) -> R,
    buttons: impl FnOnce(&mut Ui, R) -> Option<Reply>,
) -> Option<Reply> {
    ui.heading(title);
    ui.add_space(GAP);
    let content_height = (ui.available_height() - BUTTON_ROW).max(BUTTON_ROW);
    let made = egui::ScrollArea::vertical()
        .max_height(content_height)
        .auto_shrink([false, true])
        .show(ui, body)
        .inner;
    ui.separator();
    buttons(ui, made)
}

/// Text in a box of its own, inert: however it wraps, it can't pass for the signer's own words.
/// Every string a prompt shows came from the app, or was worked out from what the app sent.
pub fn boxed(ui: &mut Ui, label: &str, text: &str) {
    ui.label(RichText::new(label).strong());
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(RichText::new(inert(text)).monospace()).wrap());
    });
    ui.add_space(GAP);
}

/// A line in the warning colour.
pub fn warning(ui: &mut Ui, text: &str) {
    let colour = ui.visuals().warn_fg_color;
    ui.add(Label::new(RichText::new(text).color(colour).strong()).wrap());
}

/// A line in the error colour.
pub fn problem(ui: &mut Ui, text: &str) {
    let colour = ui.visuals().error_fg_color;
    ui.add(Label::new(RichText::new(text).color(colour)).wrap());
}

/// "Cancel", then the button that acts. Neither is a default: Enter presses neither, and neither
/// works until the prompt is armed.
fn choice(ui: &mut Ui, armed: bool, act: &str) -> Option<Reply> {
    choice_if(ui, armed, true, act)
}

/// As [`choice`], with the acting button only working once `ready`.
fn choice_if(ui: &mut Ui, armed: bool, ready: bool, act: &str) -> Option<Reply> {
    ui.horizontal(|ui| {
        if ui.add_enabled(armed, egui::Button::new("Cancel")).clicked() {
            return Some(Reply::Answer(Answer::Cancel));
        }
        ui.add_space(GAP * 2.0);
        let acted = ui
            .add_enabled(armed && ready, egui::Button::new(act))
            .clicked();
        acted.then_some(Reply::Answer(Answer::Confirm))
    })
    .inner
}

/// A single button.
fn only(ui: &mut Ui, armed: bool, text: &str, reply: Reply) -> Option<Reply> {
    ui.add_enabled(armed, egui::Button::new(text))
        .clicked()
        .then_some(reply)
}

/// Drops what egui keeps of a text field: its undo history holds copies of what was typed.
pub fn forget_text(ui: &Ui, id: Id) {
    ui.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(id));
}

/// Drops what egui keeps of every text field, for when the signer locks with backup words or a
/// name half typed.
pub fn forget_all_text(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove_by_type::<egui::text_edit::TextEditState>());
}
