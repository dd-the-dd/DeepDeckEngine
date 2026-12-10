//! Villainous choices (`faces a villainous choice`).
//!
//! A player faces a villainous choice by choosing one of two written
//! instruction programs; the chosen program is then followed. Each program
//! names who performs it: the facing player (`They discard three cards`,
//! `That player sacrifices a creature of their choice`) or the ability's
//! controller (`you may cast a spell from your hand`). The IR contract of the
//! parser's `effects/choice_procedure_frame.rs`:
//!
//! ```text
//! {"kind":"villainousChoice",
//!  "players": PLAYERS,          each player of the population faces it, in
//!                               turn order from the active player
//!  "bind": BIND,                the facing player, for the programs
//!  "options": [{"performer":"facing"|"controller", "effects":[EFFECT...]}, {...}]}
//! ```
//!
//! A facing performer runs its program as its own instruction (the engine's
//! ordinary performer rule, CR 608.2c, 109.5): every `you` of the program is
//! that player. The choice is an ordinary resolution decision of the facing
//! player, made before either program runs. Each facing is announced by a
//! `villainousChoiceFaced` event, which a replacement or a trigger may read.
use super::*;

const VILLAINOUS_KEYS: &[&str] = &["kind", "players", "bind", "options"];
const OPTION_KEYS: &[&str] = &["performer", "effects"];

fn option_supported(option: &Value) -> bool {
    option
        .as_object()
        .is_some_and(|map| map.keys().all(|key| OPTION_KEYS.contains(&key.as_str())))
        && matches!(option["performer"].as_str(), Some("facing" | "controller"))
        && option["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

/// `Some(...)` for a `villainousChoice` primitive.
pub(super) fn villainous_choice_effect_supported(effect: &Value) -> Option<bool> {
    if value_kind(effect) != Some("villainousChoice") {
        return None;
    }
    Some(
        effect.as_object().is_some_and(|map| {
            map.keys()
                .all(|key| VILLAINOUS_KEYS.contains(&key.as_str()))
        }) && binding_name_supported(&effect["bind"])
            && (player_set_reference_supported(&effect["players"])
                || player_complement_reference_supported(&effect["players"])
                || player_reference_supported(&effect["players"]))
            && effect["options"]
                .as_array()
                .is_some_and(|options| options.len() == 2 && options.iter().all(option_supported)),
    )
}

impl GameEngine {
    /// Every player of the population faces the choice in turn order from
    /// the active player; a singular reference is a population of one.
    pub(super) fn execute_villainous_choice(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let bind = effect["bind"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| EngineError::new("a villainous choice without its facing binding"))?
            .to_string();
        let options = effect["options"]
            .as_array()
            .filter(|options| options.len() == 2)
            .ok_or_else(|| EngineError::new("a villainous choice requires two programs"))?
            .clone();
        let facing = if player_set_reference_supported(&effect["players"])
            || player_complement_reference_supported(&effect["players"])
        {
            self.player_iteration_ids(&effect["players"], stack_object, bindings)?
        } else {
            vec![
                self.resolve_player(&effect["players"], stack_object, bindings)
                    .ok_or_else(|| {
                        EngineError::new("a villainous choice's facing player is unresolved")
                    })?,
            ]
        };
        for player in facing {
            if self
                .player_index(&player)
                .is_ok_and(|index| self.state.players[index].has_lost)
            {
                continue;
            }
            bindings.insert(bind.clone(), RuntimeBinding::Player(player.clone()));
            let decision_id = format!("{bind}:facing:{player}");
            let labels = vec!["First option".to_string(), "Second option".to_string()];
            self.record_event(
                "villainousChoiceFaced",
                Some(player.clone()),
                Some(stack_object.card.instance_id.clone()),
                json!({ "stackId": stack_object.id }),
            );
            self.make_resolution_decision(
                &decision_id,
                &player,
                stack_object,
                DecisionChoice::OptionSelection {
                    decision_id: decision_id.clone(),
                    options: labels.clone(),
                    prompt: "Choose one of the two villainous options.".to_string(),
                },
                labels.iter().map(|label| vec![label.clone()]).collect(),
                decisions,
                provider,
            )?;
            let chosen = decisions
                .get(&decision_id)
                .and_then(Value::as_array)
                .and_then(|selected| selected.first())
                .and_then(Value::as_str)
                .ok_or_else(|| EngineError::new("a villainous choice returned no option"))?
                .to_string();
            let index = labels
                .iter()
                .position(|label| *label == chosen)
                .ok_or_else(|| EngineError::new("a villainous choice must choose an option"))?;
            let option = &options[index];
            let mut performed = stack_object.clone();
            if option["performer"].as_str() == Some("facing") {
                performed.controller = player.clone();
            }
            self.execute_effects(
                &option["effects"],
                &performed,
                bindings,
                decisions,
                provider,
            )?;
        }
        Ok(())
    }
}
