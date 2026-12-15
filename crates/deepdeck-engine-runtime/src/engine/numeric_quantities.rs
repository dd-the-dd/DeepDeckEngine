//! Numeric quantities read from game records and card collections that the
//! Oracle numeric language composes (`NumericQuantity`). One evaluator per
//! kind, shared by the controller-relative path (static abilities,
//! intervening conditions) and the resolution path (players resolved with
//! the stack object's bindings):
//!
//! ```text
//! { kind: commanderCastsFromCommandZone, player }   CR 903.8 record
//! { kind: countOpponentsAttackedThisTurn, player }  CR 506.2, every combat
//! { kind: countDistinctManaValues, zone, where, allPlayers? }  CR 202.3
//!   zone: graveyard | hand | library (printed card filter) | battlefield
//! { kind: countManaSymbolsAmongCards, zone, where, color, allPlayers? }
//! { kind: countPlayers, players: filterPlayers }    CR 102.1-102.3 members
//! { kind: countObjectCounters, object, counter? }   CR 122.1, 608.2h LKI
//! { kind: countDieResults, binding, parity }        CR 706.2 latest roll
//! { kind: sourceAttackCount, object: self, scope }  CR 508.1a record
//! { kind: triggeringSpellKickCount }                CR 702.33d cast record
//! { kind: potentialMana, player }                   CR 107.3 bound on a
//!   resolution payment's chosen X: pool plus each source's largest output
//! ```
//!
//! `countObjectCounters` reads one resolved object: the live permanent, else
//! the last known counters of its latest departure. It never reads the
//! ability's source in place of an unresolved object.
//!
//! A shape outside this grammar is refused by `numeric_quantity_supported`;
//! an unresolvable player makes the value `None`, never zero.
//!
//! The module also owns the cost-object mana-value binding (`bindManaValueAs`
//! on a sacrifice cost, CR 601.2h, 608.2h): the value is read as last known
//! information when the cost is paid.
use super::*;

/// The zones a collection quantity reads: a card zone filtered on printed
/// characteristics, or the battlefield filtered on permanent state.
fn zone_collection_supported(expression: &Value) -> bool {
    let filter = match value_kind(&expression["zone"]) {
        Some("graveyard" | "hand" | "library") => card_filter_supported(&expression["where"]),
        Some("battlefield") => permanent_filter_supported(&expression["where"]),
        _ => false,
    };
    filter
        && player_reference_supported(&expression["zone"]["player"])
        && expression.get("allPlayers").is_none_or(Value::is_boolean)
}

/// `Some(valid)` for a kind this module owns, `None` otherwise.
pub(super) fn numeric_quantity_supported(expression: &Value) -> Option<bool> {
    if let Some(supported) = state_condition_atoms::player_quantity_supported(expression) {
        return Some(supported);
    }
    if let Some(supported) = resolution_records::resolution_record_supported(expression) {
        return Some(supported);
    }
    let supported = match value_kind(expression) {
        Some(
            "commanderCastsFromCommandZone" | "countOpponentsAttackedThisTurn" | "potentialMana",
        ) => player_reference_supported(&expression["player"]),
        Some("countDistinctManaValues") => zone_collection_supported(expression),
        Some("countManaSymbolsAmongCards") => {
            zone_collection_supported(expression)
                && matches!(
                    expression["color"].as_str(),
                    Some("W" | "U" | "B" | "R" | "G")
                )
        }
        // A bare `countPlayers` keeps its own evaluator; a population is
        // counted here (`player_query.rs`).
        Some("countPlayers") if expression.get("players").is_some() => {
            super::player_query::countable_population_supported(&expression["players"])
        }
        Some("countObjectCounters") => {
            target_reference_supported(&expression["object"])
                && expression.get("counter").is_none_or(Value::is_string)
        }
        Some("countDieResults") => {
            expression["binding"]
                .as_str()
                .is_some_and(|binding| !binding.is_empty())
                && matches!(expression["parity"].as_str(), Some("odd" | "even"))
        }
        Some("sourceAttackCount") => {
            matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            ) && matches!(expression["scope"].as_str(), Some("game" | "turn"))
        }
        Some("triggeringSpellKickCount") => true,
        // CR 122.1: one player-counter kind summed over the opponents of
        // the named player.
        Some("countOpponentCounters") => {
            player_reference_supported(&expression["player"])
                && expression["counter"]
                    .as_str()
                    .is_some_and(|counter| !counter.is_empty())
        }
        _ => return None,
    };
    Some(supported)
}

/// The largest bound of a `randomInteger` range (the Oracle grammar's
/// `RANDOM_INTEGER_MAXIMUM`): a larger bound is refused, not drawn.
const RANDOM_INTEGER_MAXIMUM: i32 = 1000;

/// `{ kind: randomInteger, minimum, maximum }`: `a number from A to B chosen
/// at random`, drawn when a `bind` records it. It is no numeric expression
/// of the shared evaluator (`numeric_quantity_supported` refuses it): the
/// draw mutates the seeded generator, so only the binding instruction reads
/// it, once, and every later reader reads the bound value.
pub(super) fn random_integer_supported(expression: &Value) -> bool {
    value_kind(expression) == Some("randomInteger")
        && match (
            integer_value(&expression["minimum"]),
            integer_value(&expression["maximum"]),
        ) {
            (Some(minimum), Some(maximum)) => {
                0 <= minimum && minimum <= maximum && maximum <= RANDOM_INTEGER_MAXIMUM
            }
            _ => false,
        }
}

/// The kinds that read a resolving object, a binding or a source: no
/// controller-relative value exists without them.
fn object_relative_quantity(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some(
            "countObjectCounters"
                | "countDieResults"
                | "sourceAttackCount"
                | "triggeringSpellKickCount"
        )
    )
}

/// The dice of the latest roll bound under `binding` whose result has the
/// expression's parity (CR 706.2): `BIND:1..BIND:count` each result. No
/// roll counts no die.
fn die_results_of_parity(expression: &Value, bindings: &BTreeMap<String, RuntimeBinding>) -> i32 {
    let Some(binding) = expression["binding"].as_str() else {
        return 0;
    };
    let even = expression["parity"].as_str() == Some("even");
    let count = match bindings.get(&format!("{binding}:count")) {
        Some(RuntimeBinding::Integer(count)) => *count,
        _ => return 0,
    };
    (1..=count)
        .filter(|index| {
            matches!(
                bindings.get(&format!("{binding}:{index}")),
                Some(RuntimeBinding::Integer(result)) if (result % 2 == 0) == even
            )
        })
        .fold(0_i32, |total, _| total.saturating_add(1))
}

/// Whether a mana symbol is of the color `symbol` (CR 107.4, 202.2): a
/// hybrid or Phyrexian symbol of that color counts once.
fn mana_symbol_has_color(mana: &str, symbol: &str) -> bool {
    mana.split('/').any(|part| part == symbol)
}

/// The mana value a sacrifice cost records (`bindManaValueAs`), read on the
/// permanent before it leaves (CR 608.2h).
pub(super) fn cost_mana_value_binding(
    cost: &Value,
    permanent: &CardInstance,
) -> Option<(String, i32)> {
    cost["bindManaValueAs"]
        .as_str()
        .map(|binding| (binding.to_string(), mana_value(&permanent.definition)))
}

impl GameEngine {
    /// One integer drawn uniformly from the inclusive range of a
    /// `randomInteger` expression with the engine's seeded generator, the
    /// source of shuffles, dice and random selections: a replay from the
    /// same seed and decisions draws the same value. No roll event is
    /// published (CR 706.1 does not apply: no die is rolled).
    pub(super) fn draw_random_integer(&mut self, expression: &Value) -> Result<i32, EngineError> {
        if !random_integer_supported(expression) {
            return Err(EngineError::new(
                "a random integer range from a non-negative minimum up to a maximum no greater than 1000",
            ));
        }
        let minimum = integer_value(&expression["minimum"])
            .ok_or_else(|| EngineError::new("a random integer minimum"))?;
        let maximum = integer_value(&expression["maximum"])
            .ok_or_else(|| EngineError::new("a random integer maximum"))?;
        Ok(rand::Rng::gen_range(&mut self.rng, minimum..=maximum))
    }

    /// The cards of the collection's zone for `player_id`, or for every
    /// player still in the game with `allPlayers`, that satisfy `where`.
    fn zone_collection_cards(
        &self,
        expression: &Value,
        player_id: &str,
    ) -> Option<Vec<&CardInstance>> {
        let zone = value_kind(&expression["zone"])?;
        let all_players = expression["allPlayers"].as_bool() == Some(true);
        let mut cards = Vec::new();
        for player in &self.state.players {
            if all_players {
                if player.has_lost {
                    continue;
                }
            } else if player.id != player_id {
                continue;
            }
            let (zone_cards, battlefield) = match zone {
                "hand" => (&player.hand, false),
                "graveyard" => (&player.graveyard, false),
                "library" => (&player.library, false),
                "battlefield" => (&player.battlefield, true),
                _ => return None,
            };
            cards.extend(zone_cards.iter().filter(|card| {
                if battlefield {
                    self.permanent_state_matches(card, &expression["where"])
                } else {
                    matches_card_filter(&card.definition, &expression["where"])
                }
            }));
        }
        if !all_players && self.player_index(player_id).is_err() {
            return None;
        }
        Some(cards)
    }

    /// The opponents `player_id` attacked with at least one creature during
    /// this turn (CR 506.2): attacking a planeswalker or a battle is not
    /// attacking its player.
    fn opponents_attacked_this_turn(&self, player_id: &str) -> i32 {
        let mut defenders = BTreeSet::new();
        for event in &self.state.events {
            if event.turn_number != self.state.turn_number
                || !matches!(event.kind.as_str(), "attackerDeclared" | "declaredAttacker")
                || event.player_id.as_deref() != Some(player_id)
            {
                continue;
            }
            if let Ok(TargetRef::Player {
                player_id: defender,
            }) = serde_json::from_value::<TargetRef>(event.detail["defender"].clone())
                && defender != player_id
            {
                defenders.insert(defender);
            }
        }
        i32::try_from(defenders.len()).unwrap_or(i32::MAX)
    }

    /// `Some(value)` for a kind this module owns, evaluated for the player
    /// the expression names (already resolved to `player_id`).
    pub(super) fn numeric_quantity(
        &self,
        expression: &Value,
        player_id: &str,
    ) -> Option<Option<i32>> {
        numeric_quantity_supported(expression)?;
        // Without a resolving object or source these are undefined, not 0.
        if object_relative_quantity(value_kind(expression)) {
            return Some(None);
        }
        if let Some(value) = self.player_quantity(expression, player_id) {
            return Some(value);
        }
        if let Some(value) = self.controller_relative_record(expression, player_id) {
            return Some(value);
        }
        let value = match value_kind(expression) {
            Some("commanderCastsFromCommandZone") => {
                let casts = self
                    .state
                    .commanders
                    .iter()
                    .filter(|commander| commander.owner_id == player_id)
                    .map(|commander| u64::from(commander.casts_from_command_zone))
                    .sum::<u64>();
                i32::try_from(casts).ok()
            }
            Some("countOpponentsAttackedThisTurn") => {
                Some(self.opponents_attacked_this_turn(player_id))
            }
            Some("potentialMana") => {
                i32::try_from(self.maximum_potential_mana(player_id, None)).ok()
            }
            Some("countOpponentCounters") => {
                let counter = expression["counter"].as_str()?;
                let total = self
                    .state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != player_id)
                    .map(|player| i64::from(player.counters.get(counter).copied().unwrap_or(0)))
                    .sum::<i64>();
                i32::try_from(total).ok()
            }
            Some("countPlayers") => self.population_member_count(&expression["players"], player_id),
            Some("countDistinctManaValues") => self
                .zone_collection_cards(expression, player_id)
                .and_then(|cards| {
                    i32::try_from(
                        cards
                            .iter()
                            .map(|card| mana_value(&card.definition))
                            .collect::<BTreeSet<_>>()
                            .len(),
                    )
                    .ok()
                }),
            Some("countManaSymbolsAmongCards") => {
                let symbol = expression["color"].as_str()?;
                self.zone_collection_cards(expression, player_id)
                    .and_then(|cards| {
                        i32::try_from(
                            cards
                                .iter()
                                .flat_map(|card| parse_mana_symbols(&card.definition.mana_cost))
                                .filter(|mana| mana_symbol_has_color(mana, symbol))
                                .count(),
                        )
                        .ok()
                    })
            }
            _ => return None,
        };
        Some(value)
    }

    /// The resolution path: the expression's player (or its zone's holder)
    /// is resolved with the stack object's bindings; without a player
    /// reference the stack object's controller reads it.
    pub(super) fn runtime_numeric_quantity(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<Option<i32>> {
        // A controller-relative count without its own resolution arm: the
        // counters of one kind on one player's permanents (CR 122.1).
        let delegated = value_kind(expression) == Some("countCountersOnPermanents");
        if !delegated {
            numeric_quantity_supported(expression)?;
        }
        if object_relative_quantity(value_kind(expression)) {
            return Some(self.object_relative_quantity(expression, stack_object, bindings));
        }
        let reference = expression
            .get("player")
            .or_else(|| expression.get("zone").and_then(|zone| zone.get("player")));
        let player_id = match reference {
            Some(reference) => match self.resolve_player(reference, stack_object, bindings) {
                Some(player_id) => player_id,
                None => return Some(None),
            },
            None => stack_object.controller.clone(),
        };
        if delegated {
            return Some(self.numeric_expression(expression, &player_id));
        }
        self.numeric_quantity(expression, &player_id)
    }
}

impl GameEngine {
    /// A quantity of one object the resolving ability names, of its own
    /// source, or of the program's latest roll (see the module grammar).
    fn object_relative_quantity(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<i32> {
        match value_kind(expression) {
            Some("countObjectCounters") => {
                // A bound object that left resolves as a card: the same
                // instance its departure record describes.
                let (TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id }) =
                    self.resolve_target(&expression["object"], stack_object, bindings)?
                else {
                    return None;
                };
                self.object_counters(&instance_id, expression["counter"].as_str())
            }
            Some("countDieResults") => Some(die_results_of_parity(expression, bindings)),
            Some("sourceAttackCount") => {
                Some(self.source_attack_count(&stack_object.card, expression["scope"].as_str()?))
            }
            Some("triggeringSpellKickCount") => {
                let count = stack_object
                    .decisions
                    .get("triggeringSpellKickCount")?
                    .as_u64()?;
                i32::try_from(count).ok()
            }
            _ => None,
        }
    }

    /// The counters of one permanent (CR 122.1): on the battlefield, its
    /// current counters; once it left, the counters of its latest departure
    /// record (CR 608.2h). Without either the value is undefined.
    pub(super) fn object_counters(&self, instance_id: &str, counter: Option<&str>) -> Option<i32> {
        if let Some((player_index, card_index)) = self.permanent_position(instance_id) {
            return Some(counter_total(
                &self.state.players[player_index].battlefield[card_index].counters,
                counter,
            ));
        }
        let departure = self.state.events.iter().rev().find(|event| {
            event.kind == "permanentLeftBattlefield"
                && event.card_instance_id.as_deref() == Some(instance_id)
        })?;
        let counters = departure.detail["lastKnownState"]["counters"].as_object()?;
        let counters = counters
            .iter()
            .filter_map(|(name, amount)| {
                Some((name.clone(), i32::try_from(amount.as_i64()?).ok()?))
            })
            .collect::<BTreeMap<_, _>>();
        Some(counter_total(&counters, counter))
    }

    /// The attack declarations of `source` as the object it is now (CR
    /// 508.1a, 400.7): this game, or this turn. A declaration of an earlier
    /// incarnation of the same card is another object's attack.
    pub(super) fn source_attack_count(&self, source: &CardInstance, scope: &str) -> i32 {
        let identity = self.object_identity_value(&source.instance_id);
        let count = self
            .state
            .events
            .iter()
            .filter(|event| {
                event.kind == "attackerDeclared"
                    && event.card_instance_id.as_deref() == Some(source.instance_id.as_str())
                    && (scope == "game" || event.turn_number == self.state.turn_number)
                    && (identity.is_null()
                        || event.detail["objectIdentity"].is_null()
                        || event.detail["objectIdentity"] == identity)
            })
            .count();
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    /// The source-relative path (static abilities, activation costs): the
    /// kinds that read the source itself. `None` for any other kind.
    pub(in crate::engine) fn source_numeric_quantity(
        &self,
        expression: &Value,
        source: Option<&CardInstance>,
    ) -> Option<Option<i32>> {
        match value_kind(expression) {
            Some("sourceAttackCount") => {
                numeric_quantity_supported(expression)?;
                Some(
                    source
                        .zip(expression["scope"].as_str())
                        .map(|(source, scope)| self.source_attack_count(source, scope)),
                )
            }
            _ => None,
        }
    }
}

/// The counters a permanent has of one kind, or of every kind (CR 122.1).
pub(super) fn counter_total(counters: &BTreeMap<String, i32>, counter: Option<&str>) -> i32 {
    match counter {
        Some(counter) => counters.get(counter).copied().unwrap_or(0),
        None => counters.values().copied().fold(0_i32, i32::saturating_add),
    }
}

#[cfg(test)]
#[path = "numeric_quantities_tests.rs"]
mod tests;
