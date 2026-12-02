//! The home screen is the idle screen. It says whether the app is talking to the signer, and
//! shows the cable's port.

use super::{problem, warning, GAP};
use crate::ports::PortInfo;
use eframe::egui::{RichText, Ui};

/// A `HomeView` is what the home screen shows, kept by the window between frames.
#[derive(Clone, Debug, Default)]
pub struct HomeView {
    /// These are the ports to pick from, as last listed.
    pub ports: Vec<PortInfo>,
    /// This is the port plugged into the cable.
    pub plugged: Option<PortInfo>,
    /// This is true once the user asked to change the port.
    pub choosing: bool,
    /// This is why the last port picked didn't open.
    pub problem: Option<String>,
    /// This is something about the signer's state the user should know.
    pub warning: Option<String>,
}

/// `Status` is the state of the running signer that the home screen shows.
pub struct Status<'a> {
    /// This is true when the app has acked the signer since the handshake last started.
    pub connected: bool,
    /// This is why the cable's port stopped working, if it stopped.
    pub cable_failure: Option<&'a str>,
}

/// A `HomeAction` is what the user chose on the home screen.
#[derive(Debug, PartialEq, Eq)]
pub enum HomeAction {
    /// The user picked this port for the cable.
    Use(PortInfo),
    /// The user asked to change the cable's port.
    Choose,
    /// The user asked to list the ports again.
    Refresh,
}

/// `show` draws the home screen into `ui` and returns the user's choice, if the user made a choice.
pub fn show(ui: &mut Ui, view: &HomeView, status: &Status) -> Option<HomeAction> {
    ui.heading(headline(view, status));
    ui.add_space(GAP);
    if let Some(why) = status.cable_failure {
        let port = view.plugged.as_ref().map_or("", |port| port.path.as_str());
        problem(
            ui,
            &format!(
                "{port} stopped working ({why}). Plug the adapter back in, then choose its port."
            ),
        );
    }
    let picking = view.choosing || view.plugged.is_none() || status.cable_failure.is_some();
    let action = match picking {
        true => picker(ui, view),
        false => plugged(ui, view),
    };
    if let Some(note) = &view.warning {
        ui.add_space(GAP);
        warning(ui, note);
    }
    action
}

fn headline(view: &HomeView, status: &Status) -> &'static str {
    match (&view.plugged, status.connected) {
        (_, _) if status.cable_failure.is_some() => "The cable's port stopped working",
        (None, _) => "Choose the cable's port",
        (Some(_), false) => "The signer is waiting for the Frostsnap app…",
        (Some(_), true) => "The Frostsnap app is connected",
    }
}

fn plugged(ui: &mut Ui, view: &HomeView) -> Option<HomeAction> {
    let port = view.plugged.as_ref()?;
    ui.label(format!("The cable is in {}.", describe(port)));
    ui.add_space(GAP);
    ui.button("Change port")
        .clicked()
        .then_some(HomeAction::Choose)
}

fn picker(ui: &mut Ui, view: &HomeView) -> Option<HomeAction> {
    ui.label("Pick the port of this laptop's serial adapter, the one the cable to the Frostsnap app's computer is plugged into.");
    ui.add_space(GAP);
    if view.ports.is_empty() {
        ui.label(
            RichText::new(
                "This laptop has no USB serial ports. Plug in the adapter, then press Refresh.",
            )
            .italics(),
        );
    }
    let mut action = None;
    for port in &view.ports {
        if ui.button(describe(port)).clicked() {
            action = Some(HomeAction::Use(port.clone()));
        }
    }
    if let Some(why) = &view.problem {
        problem(ui, why);
    }
    ui.add_space(GAP);
    if ui.button("Refresh").clicked() {
        action = Some(HomeAction::Refresh);
    }
    action
}

/// `describe` names a port as the user knows it, by its path and its adapter's product string.
fn describe(port: &PortInfo) -> String {
    let product = port
        .product
        .as_deref()
        .map_or("no product string".into(), crate::text::inert);
    format!("{} ({product})", port.path)
}
