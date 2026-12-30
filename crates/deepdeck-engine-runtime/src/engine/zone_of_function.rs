//! Zone of function (CR 113.6, 604.3): where a rule of an object functions.
//!
//! A static ability states it with `activeWhile: inZone(self, zone)`; a
//! triggered ability with `triggerZone` (absent means the battlefield,
//! CR 113.6). Every observer that asks "does this rule function from where
//! its object is" reads one typed value instead of re-matching JSON shapes.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ZoneOfFunction {
    Battlefield,
    Graveyard,
    Hand,
    Exile,
    Library,
    Stack,
    /// While the object is a spell, or being cast (CR 601.2f reductions).
    StackOrCast,
    Command,
    CommandZoneOrBattlefield,
    /// A card in its owner's graveyard or the permanent it is on the
    /// battlefield (`if NAME is in your graveyard or on the battlefield`,
    /// CR 113.6): the rule functions from both zones.
    GraveyardOrBattlefield,
    /// A card in its owner's graveyard or in exile (`You may cast this card
    /// from your graveyard or from exile`, CR 113.6).
    GraveyardOrExile,
}

impl ZoneOfFunction {
    fn from_static_zone(zone: &str) -> Option<Self> {
        Some(match zone {
            "battlefield" => Self::Battlefield,
            "graveyard" => Self::Graveyard,
            "hand" => Self::Hand,
            "exile" => Self::Exile,
            "library" => Self::Library,
            "stack" => Self::Stack,
            "stackOrCast" => Self::StackOrCast,
            "command" => Self::Command,
            "commandZoneOrBattlefield" => Self::CommandZoneOrBattlefield,
            "graveyardOrBattlefield" => Self::GraveyardOrBattlefield,
            "graveyardOrExile" => Self::GraveyardOrExile,
            _ => return None,
        })
    }

    /// Whether a rule with this zone of function functions while its object
    /// is in `zone` (engine zone names: battlefield, graveyard, hand, exile,
    /// library, stack, commandZone).
    pub(super) fn functions_in(self, zone: &str) -> bool {
        match self {
            Self::Battlefield => zone == "battlefield",
            Self::Graveyard => zone == "graveyard",
            Self::Hand => zone == "hand",
            Self::Exile => zone == "exile",
            Self::Library => zone == "library",
            Self::Stack | Self::StackOrCast => zone == "stack",
            Self::Command => zone == "commandZone",
            Self::CommandZoneOrBattlefield => matches!(zone, "commandZone" | "battlefield"),
            Self::GraveyardOrBattlefield => matches!(zone, "graveyard" | "battlefield"),
            Self::GraveyardOrExile => matches!(zone, "graveyard" | "exile"),
        }
    }

    /// Zones other than the battlefield whose static abilities feed the
    /// continuous-effect collector (CR 604.3: they say where they function).
    pub(super) fn is_card_zone_outside_battlefield(self) -> bool {
        matches!(
            self,
            Self::Graveyard | Self::Hand | Self::Exile | Self::GraveyardOrExile
        )
    }

    /// Zones outside the battlefield whose static abilities share the
    /// battlefield modifier vocabulary: the card zones above, and the
    /// command zone of a face-up plane, phenomenon, scheme, vanguard or
    /// conspiracy (CR 113.6, 311.4, 314.4, 902.6).
    fn is_static_zone_outside_battlefield(self) -> bool {
        self.is_card_zone_outside_battlefield() || self == Self::Command
    }
}

/// The zone of function a static rule states, if it is a self `inZone`.
pub(super) fn static_zone_of_function(rule: &Value) -> Option<ZoneOfFunction> {
    let active = &rule["activeWhile"];
    if value_kind(active) != Some("inZone") || value_kind(&active["object"]) != Some("self") {
        return None;
    }
    value_kind(&active["zone"]).and_then(ZoneOfFunction::from_static_zone)
}

/// The zone of function of a triggered rule. Absent means the battlefield.
pub(super) fn trigger_zone_of_function(rule: &Value) -> ZoneOfFunction {
    match rule["triggerZone"].as_str() {
        None => ZoneOfFunction::Battlefield,
        Some(zone) => ZoneOfFunction::from_static_zone(zone).unwrap_or(ZoneOfFunction::Battlefield),
    }
}

/// Whether a printed rule is a triggered ability whose zone of function
/// excludes the battlefield (CR 113.6: `triggerZone` graveyard, hand or
/// exile). Such a rule does not function on a permanent.
pub(super) fn functions_only_off_battlefield(rule: &Value) -> bool {
    value_kind(rule) == Some("triggeredAbility")
        && rule.get("triggerZone").is_some()
        && !trigger_zone_of_function(rule).functions_in("battlefield")
}

/// Event kinds whose publication routine also reads the triggered rules of
/// card-zone observers (CR 113.6): cards in a graveyard and face-up
/// command-zone cards (`graveyard_trigger_sources`), each through the
/// matcher its battlefield observers use. One list serves both zones: they
/// share every publication site. The parser mirrors it
/// (`trigger_program::CARD_ZONE_OBSERVED_EVENT_KINDS`).
pub(super) const CARD_ZONE_OBSERVED_EVENT_KINDS: [&str; 24] = [
    "stepBegan",
    "cardDrawn",
    "lifeGained",
    "controlledCreaturesAttacked",
    "crimeCommitted",
    "proliferated",
    "dieRolled",
    "coinFlipped",
    "clashed",
    "permanentExerted",
    "cardMilled",
    "cardsMilled",
    "becameMonarch",
    "librarySearched",
    "playerCountersAdded",
    "cardCycled",
    "ringTempted",
    "dungeonCompleted",
    "controlledPermanentManaAbilityActivated",
    "controlledCreaturesCombatDamageToPlayer",
    "combatDamageReceived",
    "countersPlaced",
    "roomFullyUnlocked",
    "nonManaAbilityActivated",
];

/// Whether a card-zone observer observes one event alternative:
/// a kind of [`CARD_ZONE_OBSERVED_EVENT_KINDS`]; a spell cast by a player
/// (a spell's own cast is observed on the stack); a completed keyword
/// action of a player (`abilityPerformed` without an observed permanent);
/// a damage record whose source and recipient are not the observer's own
/// permanent identity; an attack by a permanent of a controller relation;
/// or a zone change read by the entry, death and graveyard-arrival
/// publications, or the look-back departure of another permanent. A kind
/// naming the observer itself as its object (`self`) reads a permanent,
/// never a card in a graveyard or the command zone.
pub(super) fn card_zone_event_observed(event: &Value) -> bool {
    match value_kind(event) {
        Some("spellCast") => cast_events::cast_subject(event) == cast_events::CastSubject::AnySpell,
        Some("abilityPerformed") => !observed_state_events::names_observed_permanent(event),
        Some(kind) if CARD_ZONE_OBSERVED_EVENT_KINDS.contains(&kind) => event
            .get("object")
            .is_none_or(|object| !matches!(value_kind(object), Some("self" | "abilitySource"))),
        _ => {
            if let Some(pattern) = damage_events::damage_event_pattern(event) {
                return pattern.is_ok_and(|pattern| pattern.observable_off_battlefield());
            }
            if let Some(pattern) = event_model::combat_event_pattern(event) {
                return pattern.is_ok_and(|pattern| {
                    pattern.group == event_model::PublicationGroup::AttackControlled
                });
            }
            zone_change_events::zone_change_pattern(event)
                .and_then(Result::ok)
                .is_some_and(|pattern| match pattern.group {
                    zone_change_events::ZoneChangeGroup::Entry
                    | zone_change_events::ZoneChangeGroup::Death
                    | zone_change_events::ZoneChangeGroup::GraveyardArrival => true,
                    // A look-back departure of another permanent (CR
                    // 603.10a), read by the departure publication.
                    zone_change_events::ZoneChangeGroup::Departure => {
                        pattern.observes_other_objects()
                    }
                    zone_change_events::ZoneChangeGroup::Sacrifice => false,
                })
        }
    }
}

/// Whether a card in a graveyard observes one event alternative (see
/// [`card_zone_event_observed`]).
pub(super) fn graveyard_event_observed(event: &Value) -> bool {
    card_zone_event_observed(event)
}

/// Whether the zone a triggered rule declares has a runtime observer of
/// every one of its event alternatives. The battlefield and the zones with
/// their own observers (exile for suspend-like rules, the hand at the first
/// upkeep, the command zone) keep their established admission; a graveyard
/// rule is admitted only for events a graveyard card observes.
pub(super) fn trigger_zone_observed(rule: &Value) -> bool {
    match trigger_zone_of_function(rule) {
        // The battlefield observes every event; the graveyard half admits
        // only the events a graveyard card observes.
        ZoneOfFunction::Graveyard | ZoneOfFunction::GraveyardOrBattlefield => {
            triggered_event_variants(&rule["event"])
                .into_iter()
                .all(graveyard_event_observed)
        }
        ZoneOfFunction::Command => triggered_event_variants(&rule["event"])
            .into_iter()
            .all(command_zone::command_zone_event_observed),
        _ => true,
    }
}

/// A printed rule of a card outside the battlefield that observes events
/// from `zone`: a supported triggered rule whose zone of function is that
/// zone, with its metadata read off the battlefield.
pub(super) fn card_zone_trigger_rule(rule: &Value, zone: &str) -> bool {
    // A commander's eminence rule also functions from the command zone
    // (`card_zone_observers`).
    if zone == "commandZone" && card_zone_observers::command_zone_eminence_rule(rule) {
        return true;
    }
    // A rule functioning from the graveyard as well as the battlefield
    // (`if NAME is in your graveyard or on the battlefield`): on the
    // battlefield the permanent publication reads it; here only its card in
    // the graveyard is added.
    if zone == "graveyard"
        && value_kind(rule) == Some("triggeredAbility")
        && trigger_zone_of_function(rule) == ZoneOfFunction::GraveyardOrBattlefield
    {
        return triggered_rule_supported(rule)
            && GameEngine::rule_metadata_active_off_battlefield(rule);
    }
    functions_only_off_battlefield(rule)
        && trigger_zone_of_function(rule).functions_in(zone)
        && triggered_rule_supported(rule)
        && GameEngine::rule_metadata_active_off_battlefield(rule)
}

/// A static ability that functions from a zone other than the battlefield
/// ("as long as this card is in your graveyard", or any static ability of a
/// command-zone card). It shares the battlefield modifier vocabulary; only
/// its zone of function differs.
pub(super) fn card_zone_static_rule_supported(rule: &Value) -> bool {
    static_zone_of_function(rule).is_some_and(ZoneOfFunction::is_static_zone_outside_battlefield)
        && rule.get("condition").is_none_or(condition_supported)
        && rule["modifiers"].as_array().is_some_and(|modifiers| {
            !modifiers.is_empty() && modifiers.iter().all(battlefield_static_modifier_supported)
        })
}

/// An activation limit of an ability activated from its owner's hand
/// (forecast, CR 702.57a-b: `only once each turn`). The use is recorded on
/// the card in hand, which stays there when its cost only reveals it; a card
/// that leaves and returns is a new object with no use (CR 400.7). Another
/// limit or another off-battlefield zone keeps no use record and is refused.
pub(super) fn hand_activation_limit_supported(rule: &Value) -> bool {
    rule["activationZone"].as_str() == Some("hand")
        && value_kind(&rule["activationLimit"]) == Some("oncePerTurn")
        && rule["activationLimit"]["id"].is_string()
}

/// An activation limit of an ability activated from the command zone (a
/// vanguard's or conspiracy's ability, CR 902.6, 602.5b). Such a card stays
/// the same object in the command zone for the whole game (CR 902.5), so the
/// use is recorded on it exactly as on a permanent; the limit kinds are the
/// ones `activated_rule_limit_supported` reads.
pub(super) fn command_activation_limit_supported(rule: &Value) -> bool {
    rule["activationZone"].as_str() == Some("command")
        && rule["activationLimit"]["id"].is_string()
        && matches!(
            value_kind(&rule["activationLimit"]),
            Some("oncePerGameObject" | "oncePerGameObjectAbility" | "oncePerTurn" | "timesPerTurn")
        )
}

impl GameEngine {
    /// Cards in the graveyards of players still in the game whose printed
    /// triggered rules function there (CR 113.6), as trigger sources. Each
    /// is the card in its zone; "you" of an object outside the battlefield
    /// and the stack is its owner (CR 108.4a, 109.5), so the source carries
    /// its owner as controller. A card that leaves the graveyard before its
    /// trigger resolves is a new object the program's `this card` no longer
    /// finds (CR 400.7).
    pub(super) fn graveyard_trigger_sources(&self) -> Vec<(CardInstance, &'static str)> {
        self.state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.graveyard.iter())
            .filter(|card| {
                card.definition
                    .printed_rules()
                    .iter()
                    .any(|rule| card_zone_trigger_rule(rule, "graveyard"))
            })
            .map(|card| {
                let mut source = card.clone();
                source.controller = source.owner.clone();
                (source, "graveyard")
            })
            // Face-up planes, phenomena, schemes, vanguards, conspiracies and
            // emblems observe the same families from the command zone
            // (`command_zone`).
            .chain(self.command_zone_trigger_sources())
            .collect()
    }

    /// The face-up command-zone cards whose static abilities function
    /// there, each with the controller of its abilities: the planar
    /// controller for a plane or phenomenon (CR 311.5, 901.6), the owner for
    /// a scheme (CR 314.5), a vanguard or a conspiracy (CR 902.6).
    fn command_zone_static_sources(&self) -> Vec<CardInstance> {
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
            .chain(self.owned_command_cards_in_game())
            .collect()
    }

    /// CR 113.6, 604.3: the static abilities of face-up command-zone cards
    /// that state the command zone as their zone of function, as sites of
    /// the shared static collector. They share the battlefield modifier
    /// vocabulary and its activity checks; the source carries the controller
    /// of its abilities, so `you` reads the planar controller or the owner.
    pub(super) fn command_zone_static_modifier_sites(
        &self,
    ) -> Vec<static_modifier_site::BattlefieldStaticModifierSite> {
        let mut sites = Vec::new();
        for source in self.command_zone_static_sources() {
            for (rule_index, rule) in source.definition.printed_rules().iter().enumerate() {
                if static_zone_of_function(rule) != Some(ZoneOfFunction::Command)
                    || !Self::rule_metadata_active_for_source(&source, rule)
                {
                    continue;
                }
                for (modifier_index, modifier) in rule["modifiers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    sites.push(static_modifier_site::BattlefieldStaticModifierSite {
                        source: source.clone(),
                        rule_index,
                        modifier_index,
                        modifier: modifier.clone(),
                        outer_rule_supported: card_zone_static_rule_supported(rule),
                        outer_condition: rule.get("condition").cloned(),
                    });
                }
            }
        }
        sites
    }

    /// The triggered rules of graveyard trigger sources (see
    /// [`Self::graveyard_trigger_sources`]) that `observes` one occurrence,
    /// read with the matcher of the publishing event family.
    pub(super) fn card_zone_triggered_rules(
        &self,
        observes: impl Fn(&CardInstance, &Value) -> bool,
    ) -> Vec<(CardInstance, Value)> {
        self.card_zone_triggered_rules_by_zone(|source, _, rule| observes(source, rule))
    }

    /// [`Self::card_zone_triggered_rules`] with the zone each source is in
    /// (`graveyard` or `commandZone`): a publication whose observers are
    /// framed by a simultaneous event reads the frame only for graveyard
    /// cards, since a command-zone card never moves in that event.
    pub(super) fn card_zone_triggered_rules_by_zone(
        &self,
        observes: impl Fn(&CardInstance, &str, &Value) -> bool,
    ) -> Vec<(CardInstance, Value)> {
        let mut triggers = Vec::new();
        for (source, zone) in self.card_zone_observer_sources() {
            for rule in
                source.definition.printed_rules().iter().filter(|rule| {
                    card_zone_trigger_rule(rule, zone) && observes(&source, zone, *rule)
                })
            {
                triggers.push((source.clone(), rule.clone()));
            }
        }
        triggers
    }

    /// The card-zone trigger sources, each with its triggered rules that
    /// function from the zone it is in, for a publication routine that
    /// walks its observers with their rules (CR 113.6).
    pub(super) fn card_zone_observer_rules(&self) -> Vec<(CardInstance, Vec<Value>)> {
        self.card_zone_observer_sources()
            .into_iter()
            .map(|(source, zone)| {
                let rules = source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| card_zone_trigger_rule(rule, zone))
                    .cloned()
                    .collect::<Vec<_>>();
                (source, rules)
            })
            .filter(|(_, rules)| !rules.is_empty())
            .collect()
    }

    /// Whether a card-zone observer was present before a simultaneous
    /// event: a command-zone card always (it never moves in the event), a
    /// graveyard card only if the event's observer frame holds it.
    fn card_zone_observer_present(&self, zone: &str, instance_id: &str) -> bool {
        matches!(zone, "commandZone" | "exile") || self.graveyard_observer_in_frame(instance_id)
    }

    /// Look-back departure observers outside the battlefield (`Whenever a
    /// creature leaves the battlefield` on a plane, `Whenever another
    /// creature is put into your graveyard from the battlefield, ... return
    /// this card from your graveyard`), matched on the departure record. A
    /// graveyard card observes only a departure it was present before (CR
    /// 603.10a): neither the departed card nor another member of the same
    /// simultaneous event. The intervening `if` reads the departure record.
    pub(super) fn card_zone_departure_triggers(
        &self,
        record: &zone_change_events::ZoneChangeRecord<'_>,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<(CardInstance, Value)> {
        self.card_zone_triggered_rules_by_zone(|source, zone, rule| {
            source.instance_id != record.object.instance_id
                && self.card_zone_observer_present(zone, &source.instance_id)
                && self.rule_matches_zone_change(
                    rule,
                    zone_change_events::ZoneChangeGroup::Departure,
                    record,
                    source,
                )
                && self.intervening_if_admits(rule, source, decisions)
        })
    }

    /// Puts graveyard triggers on the stack with the occurrence's decisions.
    /// Returns `false` once a quantity failure stops the publication.
    pub(super) fn publish_card_zone_triggers(
        &mut self,
        triggers: Vec<(CardInstance, Value)>,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions.clone());
            if self.check_quantity_failure().is_err() {
                return false;
            }
        }
        true
    }

    /// Spell-cast observers in graveyards (`Whenever you cast a spell, ...
    /// return this card from your graveyard`), matched on the one cast
    /// record by the shared cast matcher (CR 601.2i).
    pub(super) fn graveyard_spell_cast_triggers(
        &self,
        record: &cast_events::CastEventRecord<'_>,
    ) -> Vec<(CardInstance, Value, trigger_multiplicity::TriggerOrigin)> {
        self.card_zone_triggered_rules(|source, rule| {
            triggered_event_variants(&rule["event"])
                .into_iter()
                .any(|event| {
                    self.spell_cast_matches(
                        event,
                        record,
                        source,
                        cast_events::CastSubject::AnySpell,
                    )
                })
        })
        .into_iter()
        .map(|(source, rule)| {
            (
                source,
                rule,
                trigger_multiplicity::TriggerOrigin::ObjectAbility,
            )
        })
        .collect()
    }

    /// Attack-declaration observers in graveyards (`Whenever you attack with
    /// three or more creatures, ... return this card from your graveyard`),
    /// matched by the attack batch matcher of battlefield observers.
    pub(super) fn graveyard_attack_batch_triggers(
        &self,
        attacker_ids: &[String],
    ) -> Vec<(CardInstance, Value, trigger_multiplicity::TriggerOrigin)> {
        self.card_zone_triggered_rules(|source, rule| {
            triggered_event_variants(&rule["event"])
                .into_iter()
                .any(|event| {
                    value_kind(event) == Some("controlledCreaturesAttacked")
                        && self.attack_batch_observed(event, source, attacker_ids)
                })
        })
        .into_iter()
        .map(|(source, rule)| {
            (
                source,
                rule,
                trigger_multiplicity::TriggerOrigin::ObjectAbility,
            )
        })
        .collect()
    }

    /// Card-drawn observers in graveyards, matched by the draw matcher of
    /// battlefield observers.
    pub(super) fn graveyard_card_drawn_triggers(
        &self,
        drawing_player_id: &str,
    ) -> Vec<(CardInstance, Value)> {
        self.card_zone_triggered_rules(|source, rule| {
            self.card_drawn_rule_observed(rule, source, drawing_player_id)
        })
    }

    /// Life-gain observers in graveyards (`Whenever an opponent gains
    /// life, ... return this card from your graveyard`), with the gaining
    /// player matched by the shared event player relation.
    pub(super) fn enqueue_graveyard_life_gained_triggers(&mut self, player_id: &str, amount: i32) {
        let triggers = self.card_zone_triggered_rules(|source, rule| {
            triggered_event_variants(&rule["event"])
                .into_iter()
                .any(|event| {
                    value_kind(event) == Some("lifeGained")
                        && self.event_player_reference_matches(&event["player"], source, player_id)
                })
        });
        self.publish_card_zone_triggers(
            triggers,
            &BTreeMap::from([
                (
                    "triggeringPlayerId".to_string(),
                    Value::String(player_id.to_string()),
                ),
                ("lifeGainedAmount".to_string(), Value::from(amount)),
            ]),
        );
    }

    /// Death observers in graveyards (`Whenever a creature you control
    /// dies, if this card is in your graveyard`) and in the command zone
    /// (a vanguard's `Whenever a creature you control dies`), matched on the
    /// death record. Only a card already in a graveyard before the death
    /// batch observes it (CR 603.10a): neither the dead card nor another
    /// member of the same batch sees it from the graveyard it arrives in.
    pub(super) fn graveyard_death_triggers(
        &self,
        record: &zone_change_events::ZoneChangeRecord<'_>,
        batch: &super::death_trigger_batch::DeathTriggerSourceSnapshot,
    ) -> Vec<(CardInstance, Value)> {
        self.card_zone_triggered_rules_by_zone(|source, zone, rule| {
            source.instance_id != record.object.instance_id
                && (zone == "commandZone" || batch.graveyard_observer_present(&source.instance_id))
                && self.rule_matches_zone_change(
                    rule,
                    zone_change_events::ZoneChangeGroup::Death,
                    record,
                    source,
                )
        })
    }

    /// Graveyard-arrival observers in graveyards (`Whenever a nontoken
    /// creature is put into your graveyard from the battlefield, if this
    /// card is in your graveyard`), with the arriving cards each observes.
    /// A card of the arriving batch, or of the enclosing simultaneous
    /// departure event, is not yet an observer of that batch.
    pub(super) fn graveyard_arrival_observers(
        &self,
        cards: &[CardInstance],
        from: Option<&'static str>,
    ) -> Vec<(CardInstance, Value, Vec<Value>)> {
        let mut observers = Vec::new();
        for (source, rule) in self.card_zone_triggered_rules_by_zone(|source, zone, _| {
            self.card_zone_observer_present(zone, &source.instance_id)
                && !cards
                    .iter()
                    .any(|card| card.instance_id == source.instance_id)
        }) {
            let matching = cards
                .iter()
                .filter(|card| {
                    self.rule_matches_zone_change(
                        &rule,
                        zone_change_events::ZoneChangeGroup::GraveyardArrival,
                        &zone_change_events::ZoneChangeRecord {
                            object: card,
                            from,
                            to: "graveyard",
                            reason: None,
                        },
                        &source,
                    )
                })
                .map(|card| Value::String(card.instance_id.clone()))
                .collect::<Vec<_>>();
            if !matching.is_empty() {
                observers.push((source, rule, matching));
            }
        }
        observers
    }

    /// Records one use of an off-battlefield ability's limit on its card:
    /// in hand (see [`hand_activation_limit_supported`]) or in the command
    /// zone (see [`command_activation_limit_supported`]). A source that left
    /// the hand while its costs were paid keeps no record: it is a new object.
    pub(super) fn record_hand_activation_use(
        &mut self,
        player_index: usize,
        zone_name: &str,
        instance_id: &str,
        rule: &Value,
        rule_index: usize,
    ) {
        if zone_name == "command" && command_activation_limit_supported(rule) {
            let limit = &rule["activationLimit"];
            let turn_number = self.state.turn_number;
            let Some(card) = self
                .state
                .command_zone_variants
                .owned_command_cards
                .iter_mut()
                .find(|card| card.instance_id == instance_id)
            else {
                return;
            };
            if let Some(prefix) = super::activated_rule_execution::activation_limit_use_prefix(
                limit,
                turn_number,
                rule_index,
            ) {
                let uses = super::activated_rule_execution::activation_limit_use_count(
                    card,
                    limit,
                    turn_number,
                    rule_index,
                );
                card.flags.insert(format!("{prefix}{}", uses + 1), true);
            } else if let Some(flag) = activation_limit_flag(limit, turn_number, rule_index) {
                card.flags.insert(flag, true);
            }
            return;
        }
        if zone_name != "hand" || !hand_activation_limit_supported(rule) {
            return;
        }
        let Some(flag) =
            activation_limit_flag(&rule["activationLimit"], self.state.turn_number, rule_index)
        else {
            return;
        };
        if let Some(card) = self.state.players[player_index]
            .hand
            .iter_mut()
            .find(|card| card.instance_id == instance_id)
        {
            card.flags.insert(flag, true);
        }
    }
}

#[cfg(test)]
#[path = "zone_of_function_tests.rs"]
mod tests;
