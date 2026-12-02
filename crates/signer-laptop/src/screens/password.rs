//! This module holds the device password forms. The user chooses the device password twice for
//! a new signer, and enters it to unlock an existing signer.

use super::{forget_text, problem, GAP};
use eframe::egui::{Button, Id, Key, Label, TextEdit, Ui};
use zeroize::{Zeroize, Zeroizing};

/// This is the note on the setup form, which says what the device password is and isn't.
pub const PASSWORD_NOTE: &str = "The device password unlocks this signer's shares on this \
laptop. It isn't part of any backup and changes no keys. If you forget it, restore the shares \
from their backup words.";

/// A `PasswordForm` holds what the user typed into a device password form.
#[derive(Default)]
pub struct PasswordForm {
    /// This is the device password field.
    pub password: Zeroizing<String>,
    /// This is the second field, where a new device password is typed again.
    pub again: Zeroizing<String>,
    /// This is why the last try failed.
    pub problem: Option<String>,
}

impl PasswordForm {
    /// `new_password` returns the new device password, once both fields hold the same password.
    pub fn new_password(&mut self) -> Option<Zeroizing<String>> {
        self.problem = match (self.password.is_empty(), self.password == self.again) {
            (true, _) => Some("Choose a device password.".into()),
            (false, false) => Some("The two passwords don't match.".into()),
            (false, true) => None,
        };
        self.problem.is_none().then(|| self.take())
    }

    /// `take` returns the password typed, and leaves the form empty.
    pub fn take(&mut self) -> Zeroizing<String> {
        self.again.zeroize();
        std::mem::take(&mut self.password)
    }
}

const PASSWORD: &str = "device password";
const AGAIN: &str = "device password again";

/// `setup` asks for a new signer's device password, twice. It returns the password once the user
/// submits a good password. While `busy` is true, the last password is still being used, and the
/// form says it takes a moment.
pub fn setup(
    ui: &mut Ui,
    form: &mut PasswordForm,
    busy: bool,
    notice: Option<&str>,
) -> Option<Zeroizing<String>> {
    ui.heading("Set up this signer");
    intro(ui, notice);
    ui.add(Label::new(PASSWORD_NOTE).wrap());
    ui.add_space(GAP);
    let first = ("Choose a device password", Id::unique(PASSWORD));
    field(ui, first, &mut form.password, busy);
    let again = ("Type it again", Id::unique(AGAIN));
    let entered = field(ui, again, &mut form.again, busy);
    let submitted = submit(ui, "Create signer", busy, form.problem.as_deref()) || entered;
    let password = submitted.then(|| form.new_password()).flatten()?;
    forget_text(ui, first.1);
    forget_text(ui, again.1);
    Some(password)
}

/// `unlock` asks for an existing signer's device password, and returns what the user submits.
pub fn unlock(
    ui: &mut Ui,
    form: &mut PasswordForm,
    busy: bool,
    notice: Option<&str>,
) -> Option<Zeroizing<String>> {
    ui.heading("Unlock this signer");
    intro(ui, notice);
    let only = ("Device password", Id::unique(PASSWORD));
    let entered = field(ui, only, &mut form.password, busy);
    let submitted = submit(ui, "Unlock", busy, form.problem.as_deref()) || entered;
    if !submitted || form.password.is_empty() {
        return None;
    }
    form.problem = None;
    forget_text(ui, only.1);
    Some(form.take())
}

fn intro(ui: &mut Ui, notice: Option<&str>) {
    ui.add_space(GAP);
    if let Some(notice) = notice {
        ui.add(Label::new(notice).wrap());
        ui.add_space(GAP);
    }
}

/// `field` draws a password field and its label, and returns whether the user pressed Enter in
/// the field.
fn field(ui: &mut Ui, (label, id): (&str, Id), text: &mut String, busy: bool) -> bool {
    let label = ui.label(label);
    let edit = TextEdit::singleline(text).id(id).password(true);
    let response = ui.add_enabled(!busy, edit).labelled_by(label.id);
    ui.add_space(GAP);
    response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
}

fn submit(ui: &mut Ui, text: &str, busy: bool, failed: Option<&str>) -> bool {
    if let Some(why) = failed {
        problem(ui, why);
        ui.add_space(GAP);
    }
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("This takes a moment.");
        });
        return false;
    }
    ui.add(Button::new(text)).clicked()
}
