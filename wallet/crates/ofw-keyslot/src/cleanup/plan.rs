//! Pure post-unlock and step-7 deletion plans built from an authenticated keyring and listings.

use std::collections::BTreeSet;

use crate::format::{FactorKind, Keyring, Platform};
use crate::platform::{
    binding_alias, factor_alias, parse_state_name, BIND_ALIAS_PREFIX, FACTOR_ALIAS_PREFIX,
};

/// Pure deletion plan computed from an authenticated keyring and current storage listings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CleanupPlan {
    /// State directory names, `state-` and 16 hex digits of either case, whose value isn't the
    /// live `state_gen`.
    pub(crate) erase_states: Vec<String>,
    /// Phone keystore aliases to delete (`openfrost.bind.*` first, then `openfrost.ks.*`).
    pub(crate) delete_aliases: Vec<String>,
    pub(crate) keychain: Option<crate::keychain::KeychainCleanup>,
}

impl CleanupPlan {
    /// Computes obsolete state directories and phone hardware aliases to delete.
    pub(crate) fn from_listings(keyring: &Keyring, states: &[String], aliases: &[String]) -> Self {
        let live_gen = keyring.header().state_gen;
        let erase_states = states
            .iter()
            .filter(|name| parse_state_name(name).is_some_and(|n| n != live_gen))
            .cloned()
            .collect();
        let delete_aliases = if keyring.header().platform == Platform::Phone {
            obsolete_phone_aliases(keyring, aliases)
        } else {
            Vec::new()
        };
        Self {
            erase_states,
            delete_aliases,
            keychain: None,
        }
    }

    /// Returns whether no state directory or hardware alias needs deletion.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.erase_states.is_empty() && self.delete_aliases.is_empty() && self.keychain.is_none()
    }
}

fn obsolete_phone_aliases(keyring: &Keyring, aliases: &[String]) -> Vec<String> {
    let live_bind = binding_alias(keyring.header().binding_id);
    let live_factors = live_factor_aliases(keyring);
    let mut bind_deletes = Vec::new();
    let mut factor_deletes = Vec::new();
    for alias in aliases {
        if alias.starts_with(BIND_ALIAS_PREFIX) {
            if *alias != live_bind {
                bind_deletes.push(alias.clone());
            }
        } else if alias.starts_with(FACTOR_ALIAS_PREFIX) && !live_factors.contains(alias) {
            factor_deletes.push(alias.clone());
        }
    }
    bind_deletes.extend(factor_deletes);
    bind_deletes
}

fn live_factor_aliases(keyring: &Keyring) -> BTreeSet<String> {
    let mut live = BTreeSet::new();
    for slot in keyring.slots() {
        for entry in &slot.entries {
            if matches!(entry.kind, FactorKind::PhonePin | FactorKind::Fingerprint) {
                live.insert(factor_alias(slot.id, entry.kind, entry.salt));
            }
        }
    }
    live
}

#[cfg(test)]
mod tests {
    use super::CleanupPlan;
    use crate::change::Rekey;
    use crate::entropy::Draw;
    use crate::fakes::{phone_store_at_state_gen_ten, ScriptedEntropy};
    use crate::platform::state_dir_name;

    #[test]
    fn cleanup_plan_ignores_uppercase_live_and_non_canonical_state_names() {
        let (_world, store) = phone_store_at_state_gen_ten();
        let kr = store.keyring();
        let non_canonical = vec![
            "state-000000000000000A".to_string(),
            "state-000000000000001".to_string(),
            "state-00000000000000001".to_string(),
            "state-xyz".to_string(),
        ];
        let plan = CleanupPlan::from_listings(kr, &non_canonical, &[]);
        assert!(plan.erase_states.is_empty());

        let mut mixed = non_canonical;
        mixed.push(state_dir_name(10));
        mixed.push(state_dir_name(9));
        let plan2 = CleanupPlan::from_listings(kr, &mixed, &[]);
        assert_eq!(plan2.erase_states, vec![state_dir_name(9)]);
    }

    #[test]
    fn rekey_sweeps_a_re_cased_state_directory_once_it_is_obsolete() {
        let (world, mut store) = phone_store_at_state_gen_ten();
        let re_cased = "state-000000000000000A".to_string();
        let live = world.0.borrow_mut().states.remove(&state_dir_name(10));
        world
            .0
            .borrow_mut()
            .states
            .insert(re_cased.clone(), live.expect("live state"));
        let mut rng = ScriptedEntropy::new();
        rng.queue(Draw::BindingId, vec![0xB1; 16]);
        rng.queue(Draw::MasterKey, vec![0xB2; 32]);
        world
            .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
            .expect("rekey to 11");

        let names: Vec<String> = world.0.borrow().states.keys().cloned().collect();
        assert_eq!(names, vec![state_dir_name(11)]);
        assert!(world.calls().contains(&"root.erase_state"));
    }
}
