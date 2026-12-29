//! Who makes a declared choice when it is not simply the ability's
//! controller, and which modes a modal ability may still choose.
//!
//! * A target slot `of an opponent's choice`, `of their choice` or `chosen at
//!   random` (CR 115.1, 601.2c, 603.3d) carries a typed `chooser` on its
//!   `chooseTargets` declaration: a player other than the controller picks
//!   the targets as the ability is put on the stack, or the game picks them
//!   at random. The ability's controller still controls the ability and is
//!   the player who targets (ward and other targeting rules read it).
//! * A modal choice `at random` (`chooser: random`, CR 700.2) is made by the
//!   game among the modes that can be chosen; the controller still makes the
//!   picked mode's other declarations.
//! * A modal choice an opponent makes (`chooser: anOpponent`, CR 700.2e):
//!   the controller names one of its opponents, who picks among the mode
//!   selections that have a legal declaration; the controller then makes
//!   the picked modes' other declarations.
//! * A modal choice `that hasn't been chosen [this turn]` (`history`) excludes
//!   the modes this ability of the same object already chose: since the
//!   object became that object (CR 400.7) or during this turn. Every choice
//!   of such an ability is recorded as a `modesChosen` event of its source,
//!   keyed by the ability's digest and the source's incarnation.
//!
//! The rule gate (`rule_choice_attributes_supported`) admits each attribute
//! only on the rule kinds whose declaration path applies it: delegated and
//! random targets and random or opponent-chosen modes on triggered abilities
//! (whose targets are committed after the trigger is put on the stack),
//! delegated and random target slots of activated abilities (settled once
//! the controller announced the others, `settle_activation_choosers`), mode
//! histories on triggered and activated abilities. Every other placement is
//! refused, never ignored. Both ability kinds share one pick of the choosing
//! opponent (`choose_target_chooser`).
use rand::Rng;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::{
    ActionKind, CardInstance, CastingDeclaration, DecisionKind, DecisionProvider,
    EngineDecisionRequest, EngineError, GameEngine, LegalAction, StackObject, TargetRef,
    resolution_records, value_kind,
};

/// The event recording the modes one modal ability of one object chose.
const MODES_CHOSEN_EVENT: &str = "modesChosen";

/// The decision binding the controller's pick of the choosing opponent.
const CHOOSER_PLAYER_DECISION: &str = "targetChooserPlayerId";

fn declaration_decisions(rule: &Value) -> &[Value] {
    rule["declaration"]["decisions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// The `chooseModes` declaration of a rule, if it has one.
fn modes_decision(rule: &Value) -> Option<&Value> {
    declaration_decisions(rule)
        .iter()
        .find(|decision| value_kind(decision) == Some("chooseModes"))
}

/// A declaration choosing modes or targets with a chooser or a mode history.
fn carries_choice_attribute(value: &Value) -> bool {
    matches!(value_kind(value), Some("chooseModes" | "chooseTargets"))
        && (value.get("chooser").is_some() || value.get("history").is_some())
}

/// Every declaration of `value`, at any depth, that carries an attribute.
fn count_choice_attributes(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.iter().map(count_choice_attributes).sum(),
        Value::Object(map) => {
            usize::from(carries_choice_attribute(value))
                + map.values().map(count_choice_attributes).sum::<usize>()
        }
        _ => 0,
    }
}

/// A chooser left inside a candidate set was never lowered onto its
/// declaration: no runtime reads it there.
fn has_unhoisted_chooser(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(has_unhoisted_chooser),
        Value::Object(map) => {
            map.get("candidates")
                .is_some_and(|candidates| candidates.get("chooser").is_some())
                || map.values().any(has_unhoisted_chooser)
        }
        _ => false,
    }
}

fn history_scope_supported(history: &Value) -> bool {
    matches!(
        history["scope"].as_str(),
        Some("sourceObject" | "sourceObjectThisTurn")
    )
}

fn target_chooser_supported(chooser: &Value) -> bool {
    matches!(
        value_kind(chooser),
        Some("random" | "anOpponent" | "triggeringPlayer")
    )
}

/// One delegated or random target slot of an activated ability (`target
/// creature of an opponent's choice`, `target chosen at random`, CR 115.1,
/// 602.2b): a single target whose candidate set reads no other declaration,
/// in a declaration without cross-slot constraints. The controller still
/// targets (its hexproof and ward exceptions apply); only the pick moves.
fn activation_delegated_slot_supported(rule: &Value, decision: &Value) -> bool {
    fn reads_declaration(value: &Value) -> bool {
        match value {
            Value::Object(map) => {
                matches!(
                    value_kind(value),
                    Some(
                        "boundPlayerAnchor"
                            | "chosenTarget"
                            | "chosenTargets"
                            | "decisionResult"
                            | "boundValue"
                    )
                ) || map.values().any(reads_declaration)
            }
            Value::Array(items) => items.iter().any(reads_declaration),
            _ => false,
        }
    }
    matches!(
        value_kind(&decision["chooser"]),
        Some("random" | "anOpponent")
    ) && decision["id"].is_string()
        && decision["minimum"].as_i64() == Some(1)
        && decision["maximum"].as_i64() == Some(1)
        && decision.get("condition").is_none()
        && decision.get("selectionConstraint").is_none()
        && !reads_declaration(&decision["candidates"])
        && rule["declaration"].as_object().is_some_and(|declaration| {
            declaration
                .keys()
                .all(|key| matches!(key.as_str(), "kind" | "decisions"))
        })
}

/// Whether every choice attribute a rule declares is applied by the
/// declaration path of its rule kind. A rule without such attributes is
/// unaffected.
pub(super) fn rule_choice_attributes_supported(rule: &Value) -> bool {
    // An attribute anywhere but the rule's own declaration (a reflexive or
    // delayed rule's declaration nested in an effect) has no applying path.
    let declared = declaration_decisions(rule)
        .iter()
        .filter(|decision| carries_choice_attribute(decision))
        .count();
    if count_choice_attributes(rule) != declared || has_unhoisted_chooser(rule) {
        return false;
    }
    let kind = value_kind(rule);
    let triggered = kind == Some("triggeredAbility");
    let activated = kind == Some("activatedAbility");
    let decisions = declaration_decisions(rule);
    let mut delegated_chooser: Option<&Value> = None;
    let mut delegated = false;
    for decision in decisions {
        match value_kind(decision) {
            Some("chooseModes") => {
                if let Some(history) = decision.get("history")
                    && !((triggered || activated) && history_scope_supported(history))
                {
                    return false;
                }
                if let Some(chooser) = decision.get("chooser")
                    && !(triggered && matches!(value_kind(chooser), Some("random" | "anOpponent")))
                {
                    return false;
                }
            }
            Some("chooseTargets") => {
                if let Some(chooser) = decision.get("chooser") {
                    // An activated ability's delegated or random slot is
                    // settled after its controller announced the others
                    // (`settle_activation_choosers`).
                    if activated {
                        if !activation_delegated_slot_supported(rule, decision) {
                            return false;
                        }
                        continue;
                    }
                    if !triggered || !target_chooser_supported(chooser) {
                        return false;
                    }
                    // One chooser declares every delegated slot.
                    if delegated_chooser.is_some_and(|earlier| earlier != chooser) {
                        return false;
                    }
                    delegated_chooser = Some(chooser);
                    delegated = true;
                }
            }
            _ => {
                if decision.get("chooser").is_some() || decision.get("history").is_some() {
                    return false;
                }
            }
        }
    }
    // A delegated declaration is the chooser's alone: every slot of the
    // rule is that chooser's, and no other declaration shares the request.
    !delegated
        || decisions.iter().all(|decision| {
            value_kind(decision) == Some("chooseTargets") && decision.get("chooser").is_some()
        })
}

/// An instructed mode-count upgrade (`choose both instead`) raises the
/// minimum of a `chooseModes` declaration under the same condition as its
/// maximum: a conditional value whose two branches are positive literals.
pub(super) fn conditional_mode_minimum_supported(minimum: &Value) -> bool {
    value_kind(minimum) == Some("conditionalValue")
        && [&minimum["ifTrue"], &minimum["ifFalse"]]
            .iter()
            .all(|branch| {
                value_kind(branch) == Some("integer")
                    && branch["value"].as_i64().is_some_and(|value| value >= 1)
            })
}

impl GameEngine {
    /// The modes recorded for `rule` of the incarnation of `source`, during
    /// this turn only when `this_turn`.
    fn chosen_mode_history(
        &self,
        rule: &Value,
        source: &CardInstance,
        this_turn: bool,
    ) -> Vec<Value> {
        let digest = resolution_records::ability_digest(rule);
        let incarnation = Self::incarnation_binding(source);
        self.state
            .events
            .iter()
            .filter(|event| {
                event.kind == MODES_CHOSEN_EVENT
                    && event.card_instance_id.as_deref() == Some(source.instance_id.as_str())
                    && event.detail["abilityDigest"] == digest
                    && event.detail["incarnation"] == incarnation
                    && (!this_turn || event.turn_number == self.state.turn_number)
            })
            .flat_map(|event| {
                event.detail["modes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .collect()
    }

    /// The declarations whose chosen modes were not already chosen by this
    /// ability of this object (`that hasn't been chosen [this turn]`). A rule
    /// without a mode history keeps every declaration; one whose source is
    /// not found keeps none (no history can be verified).
    pub(super) fn retain_unchosen_mode_declarations(
        &self,
        rule: &Value,
        source: Option<&CardInstance>,
        declarations: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        let Some(decision) = modes_decision(rule) else {
            return declarations;
        };
        let Some(scope) = decision["history"]["scope"].as_str() else {
            return declarations;
        };
        let Some(source) = source else {
            return Vec::new();
        };
        let id = decision["id"].as_str().unwrap_or("chosenModes");
        let chosen = self.chosen_mode_history(rule, source, scope == "sourceObjectThisTurn");
        declarations
            .into_iter()
            .filter(|declaration| {
                declaration
                    .decisions
                    .get(id)
                    .and_then(Value::as_array)
                    .is_some_and(|modes| modes.iter().all(|mode| !chosen.contains(mode)))
            })
            .collect()
    }

    /// The same filter for an activated ability, whose source is read by its
    /// instance id (CR 602.2b: a mode no longer available cannot be chosen,
    /// so an ability with none left cannot be activated).
    pub(super) fn retain_unchosen_activated_modes(
        &self,
        rule: &Value,
        source_instance_id: &str,
        declarations: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        if modes_decision(rule).is_none_or(|decision| decision.get("history").is_none()) {
            return declarations;
        }
        let source = self
            .permanent_position(source_instance_id)
            .map(|(player_index, card_index)| {
                &self.state.players[player_index].battlefield[card_index]
            })
            .or_else(|| self.card_outside_battlefield(source_instance_id));
        self.retain_unchosen_mode_declarations(rule, source, declarations)
    }

    /// Records the modes a declaration chose for a rule with a mode
    /// history, as an event of its source's current incarnation.
    pub(super) fn record_mode_choice(
        &mut self,
        rule: &Value,
        source: &CardInstance,
        controller: &str,
        decisions: &BTreeMap<String, Value>,
    ) {
        let Some(decision) = modes_decision(rule) else {
            return;
        };
        if decision.get("history").is_none() {
            return;
        }
        let id = decision["id"].as_str().unwrap_or("chosenModes");
        let Some(modes) = decisions.get(id).filter(|modes| modes.is_array()) else {
            return;
        };
        let detail = json!({
            "abilityDigest": resolution_records::ability_digest(rule),
            "incarnation": Self::incarnation_binding(source),
            "modes": modes.clone(),
        });
        self.record_event(
            MODES_CHOSEN_EVENT,
            Some(controller.to_string()),
            Some(source.instance_id.clone()),
            detail,
        );
    }

    /// Applies the choice attributes of a triggered ability's declaration
    /// before its targets are committed (CR 603.3d): the mode history, a
    /// random mode pick, then a delegated or random target choice. Returns
    /// the player who picks among the remaining declarations when it is not
    /// the controller. An empty result removes the ability (no legal
    /// choice, CR 603.3c-d).
    pub(super) fn settle_trigger_choosers(
        &mut self,
        provider: &mut dyn DecisionProvider,
        rule: &Value,
        stack_object: &StackObject,
        declarations: Vec<CastingDeclaration>,
    ) -> Result<(Option<String>, Vec<CastingDeclaration>), EngineError> {
        let mut declarations =
            self.retain_unchosen_mode_declarations(rule, Some(&stack_object.card), declarations);
        if let Some(decision) = modes_decision(rule)
            && value_kind(&decision["chooser"]) == Some("random")
        {
            let id = decision["id"].as_str().unwrap_or("chosenModes");
            let mut selections: Vec<Value> = Vec::new();
            for declaration in &declarations {
                if let Some(selection) = declaration.decisions.get(id)
                    && !selections.contains(selection)
                {
                    selections.push(selection.clone());
                }
            }
            if !selections.is_empty() {
                let picked = selections[self.rng.gen_range(0..selections.len())].clone();
                declarations.retain(|declaration| declaration.decisions.get(id) == Some(&picked));
            }
        }
        if let Some(decision) = modes_decision(rule)
            && value_kind(&decision["chooser"]) == Some("anOpponent")
        {
            let id = decision["id"].as_str().unwrap_or("chosenModes");
            let mut selections: Vec<Value> = Vec::new();
            for declaration in &declarations {
                if let Some(selection) = declaration.decisions.get(id)
                    && !selections.contains(selection)
                {
                    selections.push(selection.clone());
                }
            }
            if !selections.is_empty() {
                let opponents = self.living_opponents(&stack_object.controller);
                let chooser = match opponents.as_slice() {
                    [] => return Ok((None, Vec::new())),
                    [only] => only.clone(),
                    _ => self.choose_target_chooser(
                        provider,
                        &stack_object.card,
                        &stack_object.controller,
                        &stack_object.id,
                        opponents,
                    )?,
                };
                let picked =
                    self.choose_delegated_modes(provider, stack_object, &chooser, id, selections)?;
                declarations.retain(|declaration| declaration.decisions.get(id) == Some(&picked));
            }
        }
        let Some(chooser) = declaration_decisions(rule)
            .iter()
            .find_map(|decision| {
                decision
                    .get("chooser")
                    .filter(|_| value_kind(decision) == Some("chooseTargets"))
            })
            .cloned()
        else {
            return Ok((None, declarations));
        };
        if declarations.is_empty() {
            return Ok((None, declarations));
        }
        match value_kind(&chooser) {
            // CR 115.1: the game picks the targets among every legal
            // declaration, each equally likely.
            Some("random") => {
                let picked = self.rng.gen_range(0..declarations.len());
                Ok((None, vec![declarations.swap_remove(picked)]))
            }
            // `that player`, `of their choice`: the player the triggering
            // event recorded.
            Some("triggeringPlayer") => {
                let player = stack_object
                    .decisions
                    .get("triggeringPlayerId")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        EngineError::new(
                            "a delegated target choice names the triggering player, which the trigger did not record",
                        )
                    })?;
                Ok((Some(player.to_string()), declarations))
            }
            // `of an opponent's choice`: the controller picks one of its
            // opponents, who then picks the targets.
            Some("anOpponent") => {
                let opponents = self.living_opponents(&stack_object.controller);
                let chooser = match opponents.as_slice() {
                    [] => return Ok((None, Vec::new())),
                    [only] => only.clone(),
                    _ => self.choose_target_chooser(
                        provider,
                        &stack_object.card,
                        &stack_object.controller,
                        &stack_object.id,
                        opponents,
                    )?,
                };
                Ok((Some(chooser), declarations))
            }
            _ => Err(EngineError::new(format!(
                "unsupported target chooser {chooser}"
            ))),
        }
    }

    /// The opponents of `controller` still in the game.
    fn living_opponents(&self, controller: &str) -> Vec<String> {
        self.state
            .players
            .iter()
            .filter(|player| !player.has_lost && player.id != controller)
            .map(|player| player.id.clone())
            .collect()
    }

    /// `chooser`'s pick among the mode selections of decision `id` that have
    /// a legal declaration (CR 700.2e).
    fn choose_delegated_modes(
        &self,
        provider: &mut dyn DecisionProvider,
        stack_object: &StackObject,
        chooser: &str,
        id: &str,
        selections: Vec<Value>,
    ) -> Result<Value, EngineError> {
        let options = selections
            .iter()
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("modeChooser:{}:{index}", stack_object.id),
                kind: ActionKind::ChooseResolution,
                player_id: chooser.to_string(),
                label: format!("Choose modes {selection}"),
                card_instance_id: Some(stack_object.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(id.to_string(), selection.clone())]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("modeChooser:{}", stack_object.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: chooser.to_string(),
                source_card: Some(stack_object.card.clone()),
                source_card_instance_id: Some(stack_object.card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        choice
            .decisions
            .get(id)
            .cloned()
            .ok_or_else(|| EngineError::new("the delegated mode choice was not made"))
    }

    /// Settles the delegated and random target slots of an activated
    /// ability once its controller announced it (CR 602.2b, 601.2c, 115.1):
    /// each such slot's announced value is replaced by the pick of its
    /// chooser among the slot's legal targets for the controller. The
    /// controller remains the player who targets. A rule without such a
    /// slot keeps `targets` unchanged.
    pub(super) fn settle_activation_choosers(
        &mut self,
        provider: &mut dyn DecisionProvider,
        rule: &Value,
        source: &CardInstance,
        controller: &str,
        stack_id: &str,
        mut targets: BTreeMap<String, TargetRef>,
    ) -> Result<BTreeMap<String, TargetRef>, EngineError> {
        let delegated = declaration_decisions(rule)
            .iter()
            .filter(|decision| {
                value_kind(decision) == Some("chooseTargets") && decision.get("chooser").is_some()
            })
            .cloned()
            .collect::<Vec<_>>();
        for decision in delegated {
            if !activation_delegated_slot_supported(rule, &decision) {
                return Err(EngineError::new(format!(
                    "unsupported activated target chooser {}",
                    decision["chooser"]
                )));
            }
            let id = decision["id"].as_str().unwrap_or_default().to_string();
            let candidates = self
                .target_candidates(controller, &decision["candidates"])
                .unwrap_or_default();
            if candidates.is_empty() {
                return Err(EngineError::new(format!(
                    "the delegated target slot {id} has no legal target"
                )));
            }
            let picked = match value_kind(&decision["chooser"]) {
                // CR 115.1: the game picks, each legal target equally likely.
                Some("random") => candidates[self.rng.gen_range(0..candidates.len())].clone(),
                _ => {
                    let opponents = self.living_opponents(controller);
                    let chooser = match opponents.as_slice() {
                        [] => {
                            return Err(EngineError::new(
                                "an opponent's choice of target has no opponent",
                            ));
                        }
                        [only] => only.clone(),
                        _ => self.choose_target_chooser(
                            provider, source, controller, stack_id, opponents,
                        )?,
                    };
                    self.delegated_target_pick(
                        provider, source, &chooser, stack_id, &id, candidates,
                    )?
                }
            };
            let prefix = format!("{id}:");
            targets.retain(|target_id, _| target_id != &id && !target_id.starts_with(&prefix));
            targets.insert(id, picked);
        }
        Ok(targets)
    }

    /// The chooser's pick of one target for the slot `id`.
    fn delegated_target_pick(
        &self,
        provider: &mut dyn DecisionProvider,
        source: &CardInstance,
        chooser: &str,
        stack_id: &str,
        id: &str,
        candidates: Vec<TargetRef>,
    ) -> Result<TargetRef, EngineError> {
        let options = candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| LegalAction {
                id: format!("delegatedTarget:{stack_id}:{id}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: chooser.to_string(),
                label: format!("Choose the target of {}", source.definition.name),
                card_instance_id: Some(source.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::from([(id.to_string(), candidate.clone())]),
                target_order: vec![id.to_string()],
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("delegatedTarget:{stack_id}:{id}"),
                kind: DecisionKind::ResolutionChoice,
                player_id: chooser.to_string(),
                source_card: Some(source.clone()),
                source_card_instance_id: Some(source.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let picked = choice
            .targets
            .get(id)
            .cloned()
            .ok_or_else(|| EngineError::new("the delegated target was not picked"))?;
        if !candidates.contains(&picked) {
            return Err(EngineError::new(
                "the delegated target is not a legal target",
            ));
        }
        Ok(picked)
    }

    /// The controller's pick of the opponent who chooses the targets of a
    /// triggered or activated ability (`of an opponent's choice`).
    fn choose_target_chooser(
        &self,
        provider: &mut dyn DecisionProvider,
        source: &CardInstance,
        controller: &str,
        stack_id: &str,
        opponents: Vec<String>,
    ) -> Result<String, EngineError> {
        let options = opponents
            .iter()
            .map(|opponent| LegalAction {
                id: format!("targetChooser:{stack_id}:{opponent}"),
                kind: ActionKind::ChooseResolution,
                player_id: controller.to_string(),
                label: format!("{opponent} chooses the targets"),
                card_instance_id: Some(source.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    CHOOSER_PLAYER_DECISION.to_string(),
                    Value::from(opponent.clone()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("targetChooser:{stack_id}"),
                kind: DecisionKind::ResolutionChoice,
                player_id: controller.to_string(),
                source_card: Some(source.clone()),
                source_card_instance_id: Some(source.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        choice
            .decisions
            .get(CHOOSER_PLAYER_DECISION)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| EngineError::new("the choosing opponent was not picked"))
    }
}

#[cfg(test)]
#[path = "target_chooser_tests.rs"]
mod tests;
