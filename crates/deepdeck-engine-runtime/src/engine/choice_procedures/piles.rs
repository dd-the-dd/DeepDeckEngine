//! Pile procedures (`separate those cards into two piles`).
//!
//! A pile separation is two ordinary decisions over collections the program
//! already binds, never a recipe of its own:
//!
//! ```text
//! chooseCards {id: SPLIT, player: SEPARATOR, from: SOURCE, minimum: 0,
//!              maximum: countObjects(SOURCE)}      the cards of the first pile
//! choosePile  {id: PICK, player: CHOOSER,
//!              piles: [FIRST, SECOND]}             the chosen pile
//! ```
//!
//! The second pile is the written complement of the first (`setDifference`
//! over the source), so a pile may be empty (CR 700.3b: a pile may contain
//! no cards). `choosePile` asks the chooser to pick one of two collections it
//! is given and records the chosen collection under its id, exactly as a
//! card choice does, so every consumer (`moveCards`, `sacrificePermanents`,
//! `destroy`) reads it through `decisionResult` and the other pile through
//! `setDifference`. The primitive never learns what a consumer does with the
//! piles.
use super::*;

const PILE_CHOICE_KEYS: &[&str] = &["kind", "id", "player", "piles"];

/// `Some(...)` for a `choosePile` primitive.
pub(super) fn pile_choice_effect_supported(effect: &Value) -> Option<bool> {
    if value_kind(effect) != Some("choosePile") {
        return None;
    }
    Some(
        effect.as_object().is_some_and(|map| {
            map.keys()
                .all(|key| PILE_CHOICE_KEYS.contains(&key.as_str()))
        }) && effect["id"].as_str().is_some_and(|id| !id.is_empty())
            && player_reference_supported(&effect["player"])
            && effect["piles"].as_array().is_some_and(|piles| {
                piles.len() == 2 && piles.iter().all(object_expression_supported)
            }),
    )
}

/// The option the chooser picks for the pile at `index`: its position and
/// the cards in it, so a provider can tell two piles apart.
fn pile_label(index: usize, names: &[String]) -> String {
    if names.is_empty() {
        format!("Pile {}: no cards", index + 1)
    } else {
        format!("Pile {}: {}", index + 1, names.join(", "))
    }
}

impl GameEngine {
    /// CR 700.3: the chooser picks one of two piles. A pile may be empty.
    pub(super) fn execute_choose_pile(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let id = effect["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| EngineError::new("a pile choice without its decision id"))?
            .to_string();
        let chooser = self
            .resolve_player(&effect["player"], stack_object, bindings)
            .ok_or_else(|| EngineError::new("a pile choice whose chooser is unresolved"))?;
        let piles = effect["piles"]
            .as_array()
            .filter(|piles| piles.len() == 2)
            .ok_or_else(|| EngineError::new("a pile choice requires exactly two piles"))?
            .iter()
            .map(|pile| {
                self.resolve_runtime_object_ids_checked(pile, stack_object, bindings, decisions)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let labels = piles
            .iter()
            .enumerate()
            .map(|(index, pile)| {
                let names = pile
                    .iter()
                    .map(|card| self.card_name_for_instance(card))
                    .collect::<Vec<_>>();
                pile_label(index, &names)
            })
            .collect::<Vec<_>>();
        let decision_id = format!("{id}:pile");
        self.make_resolution_decision(
            &decision_id,
            &chooser,
            stack_object,
            DecisionChoice::OptionSelection {
                decision_id: decision_id.clone(),
                options: labels.clone(),
                prompt: "Choose one of the piles.".to_string(),
            },
            labels.iter().map(|label| vec![label.clone()]).collect(),
            decisions,
            provider,
        )?;
        let chosen_label = decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .and_then(|selected| selected.first())
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::new("a pile choice returned no pile"))?
            .to_string();
        let index = labels
            .iter()
            .position(|label| *label == chosen_label)
            .ok_or_else(|| EngineError::new("a pile choice must choose one of the piles"))?;
        decisions.insert(
            id,
            Value::Array(piles[index].iter().cloned().map(Value::String).collect()),
        );
        self.record_event(
            "pileChosen",
            Some(chooser),
            Some(stack_object.card.instance_id.clone()),
            json!({
                "stackId": stack_object.id,
                "pile": index,
                "cards": piles[index],
            }),
        );
        Ok(())
    }
}
