//! The command-zone variants: Planechase (CR 901) and Archenemy (CR 904).
//!
//! Planar and scheme cards are kept in their own typed state
//! (`GameState::command_zone_variants`): they are never in a library, a hand
//! or `EnginePlayer::command_zone` (whose cards a player may cast). A face-up
//! plane, phenomenon or scheme is a card-zone trigger source like a card in
//! a graveyard (`zone_of_function::graveyard_trigger_sources`), with its
//! controller the planar controller (CR 311.5, 901.6) or its owner (CR
//! 314.5), so the families whose publication reads those sources (steps,
//! spells cast, draws, life gains, attacks, entries, deaths, departures,
//! damage, mana abilities, keyword actions and player outcomes) observe it. The variant events themselves (`chaosEnsued`, `planarDieRolled`,
//! `planeswalked`, `phenomenonEncountered`, `schemeSetInMotion`) are
//! published here with their own matcher.

use super::*;
use deepdeck_engine_state::VariantDeck;

mod actions;
pub(super) mod emblems;
mod owned_cards;
mod planar;
mod schemes;

#[cfg(test)]
pub(super) use planar::PlanarDieFace;

/// Lowered event kinds published only by this module.
pub(super) const COMMAND_ZONE_EVENT_KINDS: [&str; 5] = [
    "chaosEnsued",
    "planarDieRolled",
    "planeswalked",
    "phenomenonEncountered",
    "schemeSetInMotion",
];

/// The decision key of the planar die special action (CR 901.9).
pub(super) const ROLL_PLANAR_DIE_DECISION: &str = "rollPlanarDie";
/// The trigger decision naming the scheme a `set a scheme in motion` event
/// set in motion (CR 701.32b: `that scheme`).
pub(super) const TRIGGERING_SCHEME_DECISION: &str = "triggeringSchemeId";

/// The command-zone card class of a definition, read from its card types
/// (the words before the type line's dash, CR 205.2a): exactly one of Plane,
/// Phenomenon or Scheme, with the Ongoing supertype only on a scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VariantCardClass {
    Plane,
    Phenomenon,
    Scheme,
    OngoingScheme,
}

impl VariantCardClass {
    pub(super) fn is_planar(self) -> bool {
        matches!(self, Self::Plane | Self::Phenomenon)
    }
}

pub(super) fn variant_card_class(definition: &CardDefinition) -> Option<VariantCardClass> {
    let types = split_type_line(&definition.type_line)
        .map_or(definition.type_line.as_str(), |(types, _)| types);
    let mut class = None;
    let mut ongoing = false;
    for word in types.split_whitespace() {
        let found = match word {
            "Plane" => Some(VariantCardClass::Plane),
            "Phenomenon" => Some(VariantCardClass::Phenomenon),
            "Scheme" => Some(VariantCardClass::Scheme),
            "Ongoing" => {
                ongoing = true;
                None
            }
            _ => return None,
        };
        if let Some(found) = found {
            if class.is_some() {
                return None;
            }
            class = Some(found);
        }
    }
    match (class?, ongoing) {
        (VariantCardClass::Scheme, true) => Some(VariantCardClass::OngoingScheme),
        (class, false) => Some(class),
        _ => None,
    }
}

/// A planar or scheme card belongs to its variant deck, never to the
/// library (CR 901.3, 904.3).
pub(in crate::engine) fn is_variant_deck_card(definition: &CardDefinition) -> bool {
    variant_card_class(definition).is_some()
        || owned_cards::is_owned_command_card(definition)
        || super::attractions::is_attraction_card(definition)
        || super::contraptions::is_contraption_card(definition)
}

/// `controllerOf(self)`: the ability's controller, the only acting player
/// the parser writes for these events (CR 701.31a, 701.32a).
fn is_source_controller(reference: &Value) -> bool {
    *reference == json!({"kind": "controllerOf", "object": {"kind": "self"}})
}

fn is_self(reference: &Value) -> bool {
    value_kind(reference) == Some("self")
}

/// Whether one variant event is a shape this module publishes; `None` for
/// any other event kind.
pub(in crate::engine) fn command_zone_event_supported(event: &Value) -> Option<bool> {
    let kind = value_kind(event)?;
    if !COMMAND_ZONE_EVENT_KINDS.contains(&kind) {
        return None;
    }
    let fields = event.as_object().map_or(0, serde_json::Map::len);
    Some(match kind {
        "chaosEnsued" => fields == 1,
        "planarDieRolled" => fields == 2 && is_source_controller(&event["player"]),
        "planeswalked" => {
            fields == 4
                && matches!(event["direction"].as_str(), Some("to" | "awayFrom"))
                && is_self(&event["object"])
                && is_source_controller(&event["player"])
        }
        "phenomenonEncountered" => {
            fields == 3 && is_self(&event["object"]) && is_source_controller(&event["player"])
        }
        "schemeSetInMotion" => {
            is_source_controller(&event["player"])
                && event.get("object").is_none_or(is_self)
                && event.get("ongoing").is_none_or(Value::is_boolean)
                && !(event.get("object").is_some() && event.get("ongoing").is_some())
                && fields
                    == 2 + usize::from(event.get("object").is_some())
                        + usize::from(event.get("ongoing").is_some())
        }
        _ => false,
    })
}

/// Whether a face-up command-zone card observes one event alternative: a
/// variant event, or an event every card-zone observer reads through the
/// shared publication sites (`zone_of_function::card_zone_event_observed`):
/// zone changes included, since a command-zone card never moves in the
/// simultaneous event it observes (CR 113.6, 603.10a).
pub(in crate::engine) fn command_zone_event_observed(event: &Value) -> bool {
    value_kind(event).is_some_and(|kind| COMMAND_ZONE_EVENT_KINDS.contains(&kind))
        || zone_of_function::card_zone_event_observed(event)
}

/// The variant effect primitives (`planeswalk`, `abandonScheme`,
/// `setSchemeInMotion`); `None` for any other kind.
pub(in crate::engine) fn supports_effect(effect: &Value) -> Option<bool> {
    let fields = effect.as_object().map_or(0, serde_json::Map::len);
    match value_kind(effect)? {
        "planeswalk" => {
            Some(fields == 2 && value_kind(&effect["player"]) == Some("planarController"))
        }
        "abandonScheme" => Some(fields == 2 && is_self(&effect["scheme"])),
        "setSchemeInMotion" => {
            Some(fields == 2 && value_kind(&effect["scheme"]) == Some("triggeringScheme"))
        }
        _ => None,
    }
}

/// Whether `rule` is a triggered rule observed from the command zone.
fn command_zone_rule(rule: &Value) -> bool {
    zone_of_function::functions_only_off_battlefield(rule)
        && zone_of_function::trigger_zone_of_function(rule) == ZoneOfFunction::Command
        && triggered_rule_supported(rule)
        && GameEngine::rule_metadata_active_off_battlefield(rule)
}

/// The players' variant cards, each a card instance of its owner with the
/// index of its definition in the deck list (unique beside library ids).
fn variant_decks(players: &[PlayerDeck], planar: bool) -> Vec<VariantDeck> {
    players
        .iter()
        .map(|player| VariantDeck {
            owner_id: player.id.clone(),
            cards: player
                .cards
                .iter()
                .enumerate()
                .filter(|(_, definition)| {
                    variant_card_class(definition).is_some_and(|class| class.is_planar() == planar)
                })
                .map(|(index, definition)| card_instance(&player.id, definition, index))
                .collect(),
        })
        .filter(|deck| !deck.cards.is_empty())
        .collect()
}

impl GameEngine {
    /// Builds the planar and scheme decks from the players' deck lists and
    /// turns the starting plane face up (CR 901.5, 904.6).
    pub(super) fn setup_command_zone_variants(&mut self, players: &[PlayerDeck]) {
        let mut planar_decks = variant_decks(players, true);
        let mut scheme_decks = variant_decks(players, false);
        for deck in planar_decks.iter_mut().chain(scheme_decks.iter_mut()) {
            deck.cards.shuffle(&mut self.rng);
        }
        self.state.command_zone_variants.planar_decks = planar_decks;
        self.state.command_zone_variants.scheme_decks = scheme_decks;
        self.setup_owned_command_cards(players);
        self.turn_up_starting_plane();
    }

    /// The face-up planar cards, schemes, vanguards, conspiracies and
    /// emblems that observe events, each with the controller of its
    /// abilities: the planar controller for a planar card (the active
    /// player, CR 901.6), the owner for a scheme (CR 314.5), a vanguard or a
    /// conspiracy (CR 902.6), and the emblem's owner (CR 114.2).
    pub(super) fn command_zone_trigger_sources(&self) -> Vec<(CardInstance, &'static str)> {
        let planar_controller = self.planar_controller_id();
        let variants = &self.state.command_zone_variants;
        variants
            .face_up_planar_cards
            .iter()
            .map(|card| {
                let mut source = card.clone();
                if let Some(controller) = &planar_controller {
                    source.controller = controller.clone();
                }
                source
            })
            .chain(variants.face_up_schemes.iter().map(|card| {
                let mut source = card.clone();
                source.controller = source.owner.clone();
                source
            }))
            // So do vanguards and conspiracies, under their owner (CR 902.6).
            .chain(self.owned_command_cards_in_game())
            // Emblems observe the same families from the command zone
            // (CR 114.4); `emblems.rs` keeps only their rules of this route.
            .chain(self.emblem_command_trigger_sources())
            .filter(|source| {
                source
                    .definition
                    .printed_rules()
                    .iter()
                    .any(command_zone_rule)
            })
            .map(|source| (source, "commandZone"))
            .collect()
    }

    /// The command-zone triggered rules of `sources` that one variant event
    /// alternative matches.
    fn command_zone_event_triggers(
        &self,
        sources: &[CardInstance],
        matches: impl Fn(&CardInstance, &Value) -> bool,
    ) -> Vec<(CardInstance, Value)> {
        let mut triggers = Vec::new();
        for source in sources {
            for rule in source.definition.printed_rules().iter().filter(|rule| {
                command_zone_rule(rule)
                    && triggered_event_variants(&rule["event"])
                        .into_iter()
                        .any(|event| matches(source, event))
            }) {
                triggers.push((source.clone(), rule.clone()));
            }
        }
        triggers
    }

    /// The current trigger sources among the face-up command-zone cards.
    fn command_zone_sources(&self) -> Vec<CardInstance> {
        self.command_zone_trigger_sources()
            .into_iter()
            .map(|(source, _)| source)
            .collect()
    }

    fn publish_command_zone_event_triggers(
        &mut self,
        triggers: Vec<(CardInstance, Value)>,
        decisions: BTreeMap<String, Value>,
    ) {
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions.clone());
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// Executes one variant effect primitive (see [`supports_effect`]).
    pub(super) fn execute_command_zone_effect(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("planeswalk") => {
                if let Some(player_id) = self.planar_controller_id() {
                    self.planeswalk(&player_id);
                }
                Ok(true)
            }
            Some("abandonScheme") => {
                self.abandon_scheme(&stack_object.card.instance_id);
                Ok(true)
            }
            Some("setSchemeInMotion") => {
                if let Some(scheme_id) = stack_object
                    .decisions
                    .get(TRIGGERING_SCHEME_DECISION)
                    .and_then(Value::as_str)
                {
                    self.set_face_up_scheme_in_motion_again(scheme_id);
                }
                Ok(true)
            }
            other => Err(EngineError::new(format!(
                "unsupported command-zone effect reached execution: {}",
                other.unwrap_or("missingKind")
            ))),
        }
    }

    /// The state-based actions of the variants: a face-up phenomenon whose
    /// triggered abilities have left the stack makes the planar controller
    /// planeswalk (CR 704.6f, 312.7); a face-up non-ongoing scheme is turned
    /// face down once no scheme's triggered ability is on the stack (CR
    /// 704.6e, 314.6).
    pub(super) fn check_command_zone_state_based_actions(&mut self) {
        self.planeswalk_away_from_resolved_phenomena();
        self.turn_down_resolved_schemes();
    }

    /// Whether a triggered ability of `instance_id` is on the stack.
    fn source_ability_on_stack(&self, instance_id: &str) -> bool {
        self.state.stack.iter().any(|object| {
            object.card.instance_id == instance_id
                && object.ability_kind.as_deref() == Some("triggeredAbility")
        })
    }
}
