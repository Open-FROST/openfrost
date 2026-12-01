//! The device password: chosen twice for a new signer, entered to unlock one.

use super::{forget_text, problem, GAP};
use eframe::egui::{Button, Id, Key, Label, TextEdit, Ui};
use zeroize::{Zeroize, Zeroizing};

pub const PASSWORD_NOTE: &str = "The device password unlocks this signer's shares on this \
laptop. It isn't part of any backup and changes no keys. If you forget it, restore the shares \
from their backup words.";

#[derive(Default)]
pub struct PasswordForm {
    pub password: Zeroizing<String>,
    pub again: Zeroizing<String>,
    /// Why the last try failed.
    pub problem: Option<String>,
}

impl PasswordForm {
    /// The new device password, once both fields hold the same one.
    pub fn new_password(&mut self) -> Option<Zeroizing<String>> {
        self.problem = match (self.password.is_empty(), self.password == self.again) {
            (true, _) => Some("Choose a device password.".into()),
            (false, false) => Some("The two passwords don't match.".into()),
            (false, true) => None,
        };
        self.problem.is_none().then(|| self.take())
    }

    /// The password typed, leaving the form empty.
    pub fn take(&mut self) -> Zeroizing<String> {
        self.again.zeroize();
        std::mem::take(&mut self.password)
    }
}

const PASSWORD: &str = "device password";
const AGAIN: &str = "device password again";

/// A new signer: the device password, twice. Returns it once the user submits a good one.
/// `busy` is shown while the last one is being used.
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
    field(
        ui,
        "Choose a device password",
        Id::unique(PASSWORD),
        &mut form.password,
        busy,
    );
    let again = field(
        ui,
        "Type it again",
        Id::unique(AGAIN),
        &mut form.again,
        busy,
    );
    let entered = again && ui.input(|input| input.key_pressed(Key::Enter));
    let submitted = submit(ui, "Create signer", busy, form.problem.as_deref()) || entered;
    let password = submitted.then(|| form.new_password()).flatten()?;
    forget_text(ui, Id::unique(PASSWORD));
    forget_text(ui, Id::unique(AGAIN));
    Some(password)
}

/// An existing signer: its device password. Returns it once the user submits it.
pub fn unlock(
    ui: &mut Ui,
    form: &mut PasswordForm,
    busy: bool,
    notice: Option<&str>,
) -> Option<Zeroizing<String>> {
    ui.heading("Unlock this signer");
    intro(ui, notice);
    let entered = field(
        ui,
        "Device password",
        Id::unique(PASSWORD),
        &mut form.password,
        busy,
    ) && ui.input(|input| input.key_pressed(Key::Enter));
    let submitted = submit(ui, "Unlock", busy, form.problem.as_deref()) || entered;
    if !submitted || form.password.is_empty() {
        return None;
    }
    form.problem = None;
    forget_text(ui, Id::unique(PASSWORD));
    Some(form.take())
}

fn intro(ui: &mut Ui, notice: Option<&str>) {
    ui.add_space(GAP);
    if let Some(notice) = notice {
        ui.add(Label::new(notice).wrap());
        ui.add_space(GAP);
    }
}

/// A password field and its label. Returns whether the user just left it.
fn field(ui: &mut Ui, label: &str, id: Id, text: &mut String, busy: bool) -> bool {
    let label = ui.label(label);
    let edit = TextEdit::singleline(text).id(id).password(true);
    let response = ui.add_enabled(!busy, edit).labelled_by(label.id);
    ui.add_space(GAP);
    response.lost_focus()
}

fn submit(ui: &mut Ui, text: &str, busy: bool, failed: Option<&str>) -> bool {
    if let Some(why) = failed {
        problem(ui, why);
        ui.add_space(GAP);
    }
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Working: this takes a moment.");
        });
        return false;
    }
    ui.add(Button::new(text)).clicked()
}
