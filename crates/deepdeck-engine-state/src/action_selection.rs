//! What a player states about the action it plays, instead of picking it from
//! a list.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::{LegalAction, TargetRef};

/// The choices a player states for one source object. Whatever it leaves out
/// is open: every action that agrees with what is stated satisfies it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionSelection {
    /// Announced values by decision id (`xValue`, `castSourceZone`,
    /// `abilityRuleIndex`, `kicked`, ...). An array matches in any order;
    /// `null` states that the action has no such decision.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub decisions: BTreeMap<String, Value>,
    /// The modes chosen, in any order, whatever the decision's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modes: Option<Vec<String>>,
    /// Targets by slot.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub targets: BTreeMap<String, TargetRef>,
    /// Objects and players that are targets, whatever their slot.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub target_ids: BTreeSet<String>,
}

impl ActionSelection {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What tells `action` apart before its costs are paid: its ability, its
    /// X and its targets. Several actions may agree with it.
    pub fn restating(action: &LegalAction) -> Self {
        Self {
            decisions: ["abilityRuleIndex", "xValue"]
                .into_iter()
                .filter_map(|id| Some((id.to_string(), action.decisions.get(id)?.clone())))
                .collect(),
            targets: action.targets.clone(),
            ..Self::default()
        }
    }

    /// A number that names this statement, the same in every process.
    pub fn digest(&self) -> u64 {
        // FNV-1a over the canonical JSON: the maps are ordered.
        serde_json::to_vec(self)
            .expect("a statement serializes")
            .iter()
            .fold(0xcbf2_9ce4_8422_2325, |digest, byte| {
                (digest ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
            })
    }

    pub fn without_targets(&self) -> Self {
        Self {
            targets: BTreeMap::new(),
            target_ids: BTreeSet::new(),
            ..self.clone()
        }
    }

    pub fn without_numbers(&self) -> Self {
        let mut open = self.clone();
        open.decisions
            .retain(|id, value| !value.is_number() || id == "abilityRuleIndex");
        open
    }

    pub fn without_modes(&self) -> Self {
        Self {
            modes: None,
            ..self.clone()
        }
    }

    /// Whether the player announced `value` for `decision_id`, or nothing.
    pub fn allows_decision(&self, decision_id: &str, value: &Value) -> bool {
        self.decisions
            .get(decision_id)
            .is_none_or(|stated| same_choice(stated, value))
    }

    /// The whole number announced for `decision_id`; `None` when it is open.
    pub fn number(&self, decision_id: &str) -> Option<i64> {
        self.decisions.get(decision_id).and_then(Value::as_i64)
    }

    /// Whether these modes are the stated ones, or none are stated.
    pub fn allows_modes(&self, chosen: &Value) -> bool {
        self.modes.as_ref().is_none_or(|stated| {
            let stated = stated.iter().map(|mode| Value::from(mode.as_str()));
            same_choice(&Value::Array(stated.collect()), chosen)
        })
    }

    /// Whether an action still being built can agree with what is stated:
    /// only the numbers, modes and targets it already holds are compared (the
    /// engine completes the other values as it builds the action).
    pub fn may_agree(
        &self,
        decisions: &BTreeMap<String, Value>,
        targets: &BTreeMap<String, TargetRef>,
    ) -> bool {
        decisions
            .iter()
            .filter(|(_, value)| value.is_number())
            .all(|(decision_id, value)| self.allows_decision(decision_id, value))
            && self.targets_agree(decisions, targets)
            && self
                .modes
                .as_ref()
                .is_none_or(|_| decisions.values().any(|value| self.allows_modes(value)))
    }

    /// Whether `action` is one the player stated.
    pub fn agrees_with(&self, action: &LegalAction) -> bool {
        self.decisions.iter().all(|(decision_id, stated)| {
            action
                .decisions
                .get(decision_id)
                .map_or(stated.is_null(), |value| same_choice(stated, value))
        }) && self.targets_agree(&action.decisions, &action.targets)
            && (self.modes.is_none()
                || action
                    .decisions
                    .values()
                    .any(|value| self.allows_modes(value)))
    }

    /// The targets of a staged slot are asked, and checked, while the spell
    /// is cast: nothing is known of them yet.
    fn targets_agree(
        &self,
        decisions: &BTreeMap<String, Value>,
        targets: &BTreeMap<String, TargetRef>,
    ) -> bool {
        decisions.contains_key(STAGED_TARGETS)
            || self
                .targets
                .iter()
                .all(|(slot, target)| targets.get(slot) == Some(target))
                && self
                    .target_ids
                    .iter()
                    .all(|id| targets.values().any(|target| target_id(target) == id))
    }
}

/// The slots of a cast whose targets are chosen while it is cast.
pub const STAGED_TARGETS: &str = "stagedTargets";

fn target_id(target: &TargetRef) -> &str {
    match target {
        TargetRef::Player { player_id } => player_id,
        TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => instance_id,
        TargetRef::StackObject { stack_id } => stack_id,
    }
}

/// Equality of two announced values; the order inside an array (modes, cards
/// given up) says nothing.
fn same_choice(stated: &Value, value: &Value) -> bool {
    match (stated, value) {
        (Value::Array(stated), Value::Array(value)) => {
            let sorted = |values: &[Value]| {
                let mut texts = values.iter().map(Value::to_string).collect::<Vec<_>>();
                texts.sort();
                texts
            };
            stated.len() == value.len() && sorted(stated) == sorted(value)
        }
        _ => stated == value,
    }
}
