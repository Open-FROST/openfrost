//! The prompts on screen, as the user meets them: a harness with the session's side to put prompts
//! up and the window's side to draw and answer the prompts. Each test file uses part of the
//! harness.
#![allow(dead_code)]

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use signer_core::ui::{Answer, Ours, OutputSummary, SignSummary, SignerUi};
use signer_laptop::prompts::{LaptopUi, Prompts};
use signer_laptop::screens::prompt::PromptView;
use signer_laptop::screens::ARM_DELAY;

pub const BACKUP: &str = "#1 MISS DRAFT FOLD BRIGHT HURRY CONCERT SOURCE CLUB EQUIP ELEGANT TOY LYRICS CAR CABIN SYRUP LECTURE TEAM EQUIP WET ECHO LINK SILVER PURCHASE LECTURE NEXT";
/// Seconds per frame: short, so a click (three frames) lands well inside the arming delay.
const STEP: f32 = 0.05;

pub struct Laptop {
    pub prompts: Prompts,
    /// The session's side: what puts prompts up and takes the answers.
    pub session: LaptopUi,
    pub view: PromptView,
}

pub fn laptop() -> Harness<'static, Laptop> {
    let prompts = Prompts::new(|| {});
    let laptop = Laptop {
        session: LaptopUi::new(prompts.clone()),
        prompts,
        view: PromptView::default(),
    };
    Harness::builder()
        .with_size([640.0, 1000.0])
        .with_step_dt(STEP)
        .build_ui_state(
            |ui, laptop: &mut Laptop| {
                laptop.view.show(ui, &laptop.prompts, Some("Vault"));
            },
            laptop,
        )
}

/// Lets the prompt on screen arm.
pub fn arm(harness: &mut Harness<Laptop>) {
    harness.run();
    let frames = (ARM_DELAY.as_secs_f32() / STEP).ceil() as usize + 1;
    harness.run_steps(frames);
}

pub fn answer(harness: &mut Harness<Laptop>) -> Option<Answer> {
    harness.run();
    harness.state_mut().session.poll()
}

/// Whether some text on screen, or some control's name, contains `text`.
pub fn shows(harness: &Harness<Laptop>, text: &str) -> bool {
    harness
        .query_all_by(|node| {
            let has = |found: Option<String>| found.is_some_and(|found| found.contains(text));
            has(node.label()) || has(node.value())
        })
        .next()
        .is_some()
}

pub fn click(harness: &mut Harness<Laptop>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

pub fn transaction(network: &str) -> SignSummary {
    let output = |destination: &str, sats, ours| OutputSummary {
        destination: destination.into(),
        amount: bitcoin::Amount::from_sat(sats),
        ours,
    };
    SignSummary::Bitcoin {
        network: network.into(),
        outputs: vec![
            output("tb1qrecipient", 60_000, None),
            output("tb1pchange", 39_000, Some(Ours::Change)),
        ],
        fee: bitcoin::Amount::from_sat(1_000),
        fee_rate_sats_per_vbyte: Some(6.9),
    }
}

pub fn type_into(harness: &mut Harness<Laptop>, label: &str, text: &str) {
    harness.get_by_label(label).click();
    harness.run();
    harness.get_by_label(label).type_text(text);
    harness.run();
}
