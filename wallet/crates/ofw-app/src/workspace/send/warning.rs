use super::*;
use crate::{Issuance, Signer};

#[derive(Clone, Copy)]
pub(super) enum Answer {
    Finish,
    Changed,
    Refused(&'static str),
}

#[derive(PartialEq, Eq)]
pub(super) struct Warning {
    pub(super) key: Option<Field>,
    pub(super) message: &'static str,
}

impl Warning {
    pub(super) fn problem(problem: &Problem) -> Self {
        let (key, message) = Flow::describe_problem(problem);
        Self { key, message }
    }
}

impl Answer {
    pub(super) fn warning(self, marked: Option<Field>) -> Warning {
        let (key, message) = match self {
            Self::Finish => (marked, "Finish editing the field first."),
            Self::Changed => (None, "Payment changed. Review it again."),
            Self::Refused(message) => (None, message),
        };
        Warning { key, message }
    }

    pub(super) fn expired(self, changed: bool, marked: Option<Field>) -> bool {
        match self {
            Self::Finish => marked.is_none(),
            Self::Changed | Self::Refused(_) => changed,
        }
    }
}

impl Flow {
    pub(super) fn derived(
        &self,
        book: &Issuance,
        coins: &[Coin],
        signers: &[Signer],
    ) -> Option<Warning> {
        if self.detail {
            return None;
        }
        match self.stage {
            Stage::Compose | Stage::Coins => {
                #[cfg(test)]
                CHECKS.set(CHECKS.get() + 1);
                self.draft
                    .problem(book, coins)
                    .as_ref()
                    .map(Warning::problem)
            }
            Stage::Review => self.review_problem(signers),
            _ => None,
        }
    }

    pub(super) fn review_problem(&self, signers: &[Signer]) -> Option<Warning> {
        if let Some(key) = self.invalid_note() {
            return Some(Warning {
                key: Some(key),
                message: "Use 1 to 80 characters or leave blank.",
            });
        }
        if let Err(problem) = self.plan.as_ref()?.labelled(&self.draft.label) {
            return Some(Warning::problem(&problem));
        }
        (!self.valid_threshold(signers)).then_some(Warning {
            key: None,
            message: "Check the wallet signer threshold.",
        })
    }

    pub(super) fn first_mark(&self, root: &mut dyn Widget) -> Option<Field> {
        self.fields
            .keys()
            .copied()
            .find(|&key| self.input(root, key).is_some_and(|f| f.has_preedit()))
    }

    pub(super) fn link(&self, root: &mut dyn Widget, warning: Option<&Warning>) -> Option<NodeId> {
        let key = warning.and_then(|w| w.key);
        for &field in self.fields.keys() {
            if let Some(input) = self.input(root, field) {
                let invalid = Some(field) == key;
                input.set_invalid(invalid);
                input.set_described_by(self.hint.filter(|_| invalid));
            }
        }
        self.fields.get(&key?).copied()
    }
}

pub(in crate::workspace) enum Check {
    Event,
    Layout,
    Refresh,
}

impl Workspace {
    pub(super) fn send_warning(&self, marked: Option<Field>) -> Option<Warning> {
        let f = &self.flow;
        if let Some(answer) = f.answer {
            return Some(answer.warning(marked));
        }
        if !f.asked {
            return None;
        }
        let coins = match f.stage {
            Stage::Compose | Stage::Coins => self.current_coins(),
            _ => Vec::new(),
        };
        let warning = f.derived(&self.receive.book, &coins, self.signers.participants())?;
        (f.stage != Stage::Coins || warning.key.is_none()).then_some(warning)
    }

    pub(in crate::workspace) fn settle_send(&mut self, check: Check) -> bool {
        // A press has already read these widgets and may have replaced their values.
        if self.flow.dirty && !self.flow.preserve_focus {
            return true;
        }
        let f = &mut self.flow;
        let (changed, marked) = f.read(self.layer.background_mut()).unwrap_or((true, None));
        let expired = f.answer.is_some_and(|a| a.expired(changed, marked));
        if expired {
            f.answer = None;
        }
        if matches!(check, Check::Event) && !changed && !expired {
            return f.dirty;
        }
        let warning = self.send_warning(marked);
        let f = &mut self.flow;
        f.link(self.layer.background_mut(), warning.as_ref());
        if f.error != warning {
            if matches!(check, Check::Refresh) && f.answer.is_none() {
                self.receive.announcement = warning.map(|w| Announcement::polite(w.message));
            }
            f.preserve_focus = true;
            f.dirty = true;
        }
        f.dirty
    }
}

#[cfg(test)]
thread_local! {
    static CHECKS: Cell<usize> = const { Cell::new(0) };
}

#[test]
fn only_a_committed_edit_rechecks_funding_on_the_event_path() {
    use ofw_ui::{A11yAction, A11yResult, Mods};
    let mut app = crate::wallet(crate::fixtures::normal());
    let _ = app.update_root(|root, _| {
        let w = child::<Workspace>(root).unwrap();
        w.requested.set(Page::Send);
        w.flow.draft.payees[0] = Payee::new(EXAMPLE, "40000000");
    });
    let tree = app.a11y_snapshot();
    let named = |name: &str| tree.nodes.iter().find(|n| n.name == name).unwrap();
    let review = named("Review").id;
    let result = app.perform_a11y(review, A11yAction::Press, None).0;
    assert_eq!(result, A11yResult::Handled);
    let amount = named("Amount 1 in sats");
    assert!(app.set_focus(Some(amount.id)).0);
    CHECKS.set(0);
    app.handle(Event::MouseMove {
        at: amount.bounds.origin(),
        mods: Mods::NONE,
    });
    assert_eq!(CHECKS.get(), 0);
    app.handle(Event::Text("1".into()));
    assert!(CHECKS.get() > 0);
}
