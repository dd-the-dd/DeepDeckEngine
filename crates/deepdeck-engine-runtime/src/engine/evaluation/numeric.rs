//! Numeric-expression evaluation.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn numeric_expression(
        &self,
        expression: &Value,
        controller_id: &str,
    ) -> Option<i32> {
        if let Some(value) = self.numeric_quantity(expression, controller_id) {
            return value;
        }
        if let Some(value) = self.source_numeric_aggregate(expression, controller_id, None) {
            return value;
        }
        if let Some(value) = integer_value(expression) {
            return Some(value);
        }
        // A relation count reads its anchor from a source: undefined here.
        if let Some(count) =
            self.related_permanent_count_with_source(expression, controller_id, None)
        {
            return count;
        }
        match value_kind(expression) {
            Some("opponentExtremum") => self.opponent_extremum(expression, controller_id),
            Some("cardsDiscardedThisTurn") => Some(
                self.state
                    .events
                    .iter()
                    .filter(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "cardDiscarded"
                            && event.player_id.as_deref() == Some(controller_id)
                    })
                    .count()
                    .min(i32::MAX as usize) as i32,
            ),
            Some("startingDeckSizeAtLeast") => {
                let threshold = usize::try_from(integer_value(&expression["threshold"])?).ok()?;
                let amount = integer_value(&expression["amount"])?;
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    (self.state.players[player_index].starting_deck_size >= threshold)
                        .then_some(amount)
                        .unwrap_or(0),
                )
            }
            Some("negate") => self
                .numeric_expression(&expression["operand"], controller_id)
                .map(|value| value.saturating_neg()),
            Some("multiply") => self
                .numeric_expression(
                    expression.get("left").unwrap_or(&expression["value"]),
                    controller_id,
                )
                .zip(self.numeric_expression(
                    expression.get("right").unwrap_or(&expression["factor"]),
                    controller_id,
                ))
                .map(|(value, factor)| value.saturating_mul(factor)),
            Some("subtract") => self
                .numeric_expression(&expression["left"], controller_id)
                .zip(self.numeric_expression(&expression["right"], controller_id))
                .map(|(left, right)| left.saturating_sub(right)),
            Some("add") => self
                .numeric_expression(&expression["left"], controller_id)
                .zip(self.numeric_expression(&expression["right"], controller_id))
                .map(|(left, right)| left.saturating_add(right)),
            Some("divide") => self
                .numeric_expression(&expression["left"], controller_id)
                .zip(self.numeric_expression(&expression["right"], controller_id))
                .and_then(|(left, right)| divide_integer(left, right, &expression["round"])),
            // Every spell and ability on the stack (CR 405.1): the upper
            // bound of a declaration of any number of stack targets.
            Some("countStackObjects") => i32::try_from(self.state.stack.len()).ok(),
            Some("countPermanents") => {
                let ownership_matches =
                    |card: &CardInstance, player_id: &str| match expression["ownership"].as_str() {
                        Some("owned") => card.owner == player_id,
                        Some("notOwned") => card.owner != player_id,
                        _ => true,
                    };
                if expression["allPlayers"].as_bool() == Some(true) {
                    return Some(
                        self.state
                            .players
                            .iter()
                            .filter(|player| !player.has_lost)
                            .flat_map(|player| player.battlefield.iter())
                            .filter(|card| {
                                ownership_matches(card, controller_id)
                                    && self.permanent_state_matches(card, &expression["where"])
                            })
                            .count() as i32,
                    );
                }
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            ownership_matches(card, controller_id)
                                && self.permanent_state_matches(card, &expression["where"])
                        })
                        .count() as i32,
                )
            }
            Some("countPermanentsControlledByOpponents") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|card| self.permanent_state_matches(card, &expression["where"]))
                    .count() as i32,
            ),
            Some("greatestSharedCreatureTypeCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                let mut counts = BTreeMap::<String, i32>::new();
                for permanent in self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|permanent| self.permanent_is_creature(permanent))
                {
                    if let Some((_, subtypes)) = permanent.definition.type_line.split_once(" - ") {
                        for subtype in subtypes.split_whitespace() {
                            *counts.entry(subtype.to_ascii_lowercase()).or_default() += 1;
                        }
                    }
                }
                Some(counts.values().copied().max().unwrap_or(0))
            }
            Some("countDistinctPowers") => self.distinct_power_count(expression, controller_id),
            Some("countDistinctPermanentNames") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .map(|card| card.definition.name.to_ascii_lowercase())
                        .collect::<BTreeSet<_>>()
                        .len() as i32,
                )
            }
            Some("countDistinctCardTypes") => {
                let cards = if value_kind(&expression["zone"]) == Some("anyGraveyard") {
                    self.state
                        .players
                        .iter()
                        .flat_map(|player| player.graveyard.iter())
                        .collect::<Vec<_>>()
                } else {
                    let player_index = self.player_index(controller_id).ok()?;
                    self.state.players[player_index]
                        .graveyard
                        .iter()
                        .collect::<Vec<_>>()
                };
                Some(
                    cards
                        .into_iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .flat_map(|card| {
                            card.definition
                                .type_line
                                .split(['-', '\u{2014}'])
                                .next()
                                .unwrap_or_default()
                                .split_whitespace()
                        })
                        .filter_map(|card_type| {
                            let normalized = card_type.to_ascii_lowercase();
                            matches!(
                                normalized.as_str(),
                                "artifact"
                                    | "battle"
                                    | "creature"
                                    | "enchantment"
                                    | "instant"
                                    | "kindred"
                                    | "land"
                                    | "planeswalker"
                                    | "sorcery"
                            )
                            .then_some(normalized)
                        })
                        .collect::<BTreeSet<_>>()
                        .len() as i32,
                )
            }
            Some("domainCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                let basic_types = self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|card| is_land(&card.definition))
                    .flat_map(|card| self.static_basic_land_mana(card))
                    .flatten()
                    .collect::<BTreeSet<_>>();
                Some(basic_types.len() as i32)
            }
            Some("greatestPower" | "greatestToughness") => {
                let player_index = self.player_index(controller_id).ok()?;
                self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .map(|card| {
                        if value_kind(expression) == Some("greatestPower") {
                            self.current_power(card)
                        } else {
                            self.current_toughness(card)
                        }
                    })
                    .max()
                    .or(Some(0))
            }
            Some("greatestPowerAmongCards") => {
                let player_id = match value_kind(&expression["zone"]["player"]) {
                    Some("controller" | "abilityController") => controller_id.to_string(),
                    _ => return None,
                };
                let player_index = self.player_index(&player_id).ok()?;
                self.state.players[player_index]
                    .graveyard
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .filter_map(|card| {
                        card.definition
                            .power
                            .as_deref()
                            .and_then(|power| power.parse::<i32>().ok())
                    })
                    .max()
                    .or(Some(0))
            }
            Some("sumPowers") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            self.permanent_matches_effective_filter(card, &expression["where"])
                        })
                        .map(|card| self.current_power(card))
                        .sum(),
                )
            }
            Some("countOpponents") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .count() as i32,
            ),
            // CR 506.2, 702.121a: the active player is the attacking player;
            // the opponents its declared attackers attacked this combat (a
            // player, not one of that player's planeswalkers or battles).
            Some("countOpponentsAttackedThisCombat") => Some(
                if self
                    .state
                    .players
                    .get(self.state.active_player)
                    .is_some_and(|active| active.id == controller_id)
                {
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost && player.id != controller_id)
                        .filter(|player| {
                            self.state.combat.attackers.iter().any(|attack| {
                                matches!(
                                    &attack.defender,
                                    TargetRef::Player { player_id } if *player_id == player.id
                                )
                            })
                        })
                        .count() as i32
                } else {
                    0
                },
            ),
            Some("greatestOpponentPermanentCount") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .map(|player| {
                        player
                            .battlefield
                            .iter()
                            .filter(|card| {
                                matches_card_filter(&card.definition, &expression["where"])
                            })
                            .count() as i32
                    })
                    .max()
                    .unwrap_or(0),
            ),
            Some("countPlayerZonesByCardCount") => {
                let threshold = i64::from(integer_value(&expression["count"])?);
                let operator = expression["operator"].as_str()?;
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost)
                        .filter(|player| {
                            let count = match expression["zone"].as_str() {
                                Some("graveyard") => player.graveyard.len(),
                                Some("hand") => player.hand.len(),
                                Some("library") => player.library.len(),
                                _ => return false,
                            };
                            i64::try_from(count)
                                .ok()
                                .is_some_and(|count| match operator {
                                    ">=" => count >= threshold,
                                    "<=" => count <= threshold,
                                    _ => false,
                                })
                        })
                        .count() as i32,
                )
            }
            // The players still in the game (CR 102.1, 800.4a): the bound of
            // `any number of target players`, read before anything resolves.
            Some("countPlayers") if expression.get("players").is_none() => i32::try_from(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .count(),
            )
            .ok(),
            Some("minimumHandSize") => self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .map(|player| player.hand.len() as i32)
                .min()
                .or(Some(0)),
            Some("greatestHandSize") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .map(|player| player.hand.len() as i32)
                    .max()
                    .unwrap_or(0),
            ),
            Some("greatestOpponentHandSize") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .map(|player| player.hand.len() as i32)
                    .max()
                    .unwrap_or(0),
            ),
            Some("manaPoolSize") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(self.state.players[player_index].mana_pool.len() as i32)
            }
            Some("manaPoolSymbolCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                let symbol = expression["symbol"].as_str()?;
                Some(
                    self.state.players[player_index]
                        .mana_pool
                        .iter()
                        .filter(|mana| mana.symbol == symbol)
                        .count() as i32,
                )
            }
            Some("lifeGainedThisTurn" | "lifeLostThisTurn") => {
                let lost = value_kind(expression) == Some("lifeLostThisTurn");
                Some(
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.player_id.as_deref() == Some(controller_id)
                        })
                        .filter_map(|event| match (event.kind.as_str(), lost) {
                            ("lifeLost", true) | ("lifeGained", false) => {
                                integer_value(&event.detail["amount"])
                            }
                            // CR 120.3a: damage dealt to a player causes that
                            // player to lose that much life.
                            ("damageDealt", true) => event_history::life_lost_to_damage(event),
                            _ => None,
                        })
                        .sum(),
                )
            }
            Some("countEvents" | "countEventsThisTurn" | "countEventsPreviousTurn") => {
                self.event_history_count(expression, controller_id, None)
            }
            Some("devotion") => {
                let symbols = devotion_symbols(&expression["colors"])?;
                let player_index = self.player_index(controller_id).ok()?;
                // CR 700.5, 700.5a: each mana symbol in the mana costs of the
                // player's permanents that is any of the colors, counted once
                // (a hybrid of two listed colors is one symbol); not the
                // number of permanents of those colors.
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .flat_map(|card| parse_mana_symbols(&card.definition.mana_cost))
                        .filter(|mana| mana.split('/').any(|part| symbols.contains(&part)))
                        .count() as i32,
                )
            }
            Some("commanderColorIdentityCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .library
                        .iter()
                        .chain(&self.state.players[player_index].hand)
                        .chain(&self.state.players[player_index].battlefield)
                        .chain(&self.state.players[player_index].graveyard)
                        .chain(&self.state.players[player_index].exile)
                        .chain(&self.state.players[player_index].sideboard)
                        .chain(&self.state.players[player_index].command_zone)
                        .filter(|card| is_commander_definition(&card.definition))
                        .flat_map(|card| card_color_symbols(&card.definition))
                        .collect::<BTreeSet<_>>()
                        .len() as i32,
                )
            }
            Some("countCards") => {
                if expression["allPlayers"].as_bool() == Some(true) {
                    let count = self
                        .state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost)
                        .map(|player| {
                            let cards = match value_kind(&expression["zone"]) {
                                Some("hand") => &player.hand,
                                Some("graveyard") => &player.graveyard,
                                Some("library") => &player.library,
                                _ => return 0,
                            };
                            cards
                                .iter()
                                .filter(|card| {
                                    matches_card_filter(&card.definition, &expression["where"])
                                })
                                .count()
                        })
                        .sum::<usize>();
                    return i32::try_from(count).ok();
                }
                let player_index = self.player_index(controller_id).ok()?;
                let cards = match value_kind(&expression["zone"]) {
                    Some("hand") => &self.state.players[player_index].hand,
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("library") => &self.state.players[player_index].library,
                    // The cards the player owns in exile (CR 108.3, 406.1).
                    Some("exile") if expression["zone"].get("linkedSource").is_none() => {
                        &self.state.players[player_index].exile
                    }
                    _ => return None,
                };
                Some(
                    cards
                        .iter()
                        // CR 406.3a, 708.2: a face-down card has no
                        // characteristics a filter could read.
                        .filter(|card| {
                            expression["where"].is_null()
                                || !card.flags.get("faceDown").copied().unwrap_or(false)
                        })
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .count() as i32,
                )
            }
            Some("sumManaValues") => {
                let player_index = self.player_index(controller_id).ok()?;
                let cards = match value_kind(&expression["zone"]) {
                    Some("battlefield") => &self.state.players[player_index].battlefield,
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("hand") => &self.state.players[player_index].hand,
                    _ => return None,
                };
                Some(
                    cards
                        .iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .map(|card| mana_value(&card.definition))
                        .sum(),
                )
            }
            Some("greatestManaValue") => {
                let player_index = self.player_index(controller_id).ok()?;
                let cards = match value_kind(&expression["zone"]) {
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("hand") => &self.state.players[player_index].hand,
                    Some("library") => &self.state.players[player_index].library,
                    None => &self.state.players[player_index].battlefield,
                    _ => return None,
                };
                cards
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .map(|card| mana_value(&card.definition))
                    .max()
                    .or(Some(0))
            }
            Some("countCountersOnPermanents") => {
                let player_index = self.player_index(controller_id).ok()?;
                let counter = expression["counter"].as_str()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .map(|card| card.counters.get(counter).copied().unwrap_or(0))
                        .sum(),
                )
            }
            Some("countPlayerCounters") => {
                let player_index = self.player_index(controller_id).ok()?;
                let counter = expression["counter"].as_str()?;
                Some(
                    self.state.players[player_index]
                        .counters
                        .get(counter)
                        .copied()
                        .unwrap_or(0),
                )
            }
            Some("lifeTotal") => {
                // The shared source-relative reader: `controllerOf(self)` is
                // the ability controller (the caster, while casting).
                let player_id = numeric_evaluation::source_relative_numeric_player(
                    &expression["player"],
                    controller_id,
                    None,
                )?;
                let player_index = self.player_index(player_id).ok()?;
                Some(self.state.players[player_index].life)
            }
            _ => None,
        }
    }

    pub(in crate::engine) fn numeric_expression_with_source(
        &self,
        expression: &Value,
        controller_id: &str,
        source: Option<&CardInstance>,
    ) -> Option<i32> {
        // A count of one named player's permanents (CR 109.4) is read for
        // that player, not for the evaluating controller: `creatures the
        // attacking player controls` counts the active player's (CR 506.2).
        if value_kind(expression) == Some("countPermanents")
            && expression["allPlayers"].as_bool() != Some(true)
        {
            let counted = match value_kind(&expression["player"]) {
                Some("activePlayer") => self
                    .state
                    .players
                    .get(self.state.active_player)
                    .map(|player| player.id.clone()),
                // CR 614.12: no player is counted while none is stored.
                Some("storedPlayer") => {
                    Some(expression["player"]["playerId"].as_str()?.to_string())
                }
                _ => numeric_evaluation::source_relative_numeric_player(
                    &expression["player"],
                    controller_id,
                    source,
                )
                .map(ToOwned::to_owned),
            };
            if let Some(player_id) = counted
                && player_id != controller_id
            {
                return self.numeric_expression_with_source(expression, &player_id, source);
            }
        }
        // `the number of cards in the chosen player's hand` (CR 614.12):
        // the zone of the player the source stored, or none while no player
        // is stored.
        if value_kind(expression) == Some("countCards")
            && value_kind(&expression["zone"]["player"]) == Some("storedPlayer")
        {
            let player_id = expression["zone"]["player"]["playerId"].as_str()?;
            return self.numeric_expression(expression, player_id);
        }
        if let Some(value) = self.source_numeric_quantity(expression, source) {
            return value;
        }
        if let Some(count) = self.linked_exile_count_with_source(expression, source) {
            return count;
        }
        if let Some(value) = self.source_numeric_aggregate(expression, controller_id, source) {
            return value;
        }
        if let Some(count) =
            self.related_permanent_count_with_source(expression, controller_id, source)
        {
            return count;
        }
        if matches!(
            value_kind(expression),
            Some("countEvents" | "countEventsThisTurn" | "countEventsPreviousTurn")
        ) {
            return self.event_history_count(expression, controller_id, source);
        }
        // `half your life, rounded up` (CR 107.1a): a quotient whose operand
        // reads a source-relative fact is evaluated with the same source.
        if value_kind(expression) == Some("divide") {
            let left =
                self.numeric_expression_with_source(&expression["left"], controller_id, source)?;
            let right =
                self.numeric_expression_with_source(&expression["right"], controller_id, source)?;
            return divide_integer(left, right, &expression["round"]);
        }
        // `you have max speed` read for the source's controller while
        // another player activates (CR 702.179): the record of the player
        // the reference names, not of the evaluating player.
        if value_kind(expression) == Some("countPlayerCounters") {
            if let Some(player_id) = numeric_evaluation::source_relative_numeric_player(
                &expression["player"],
                controller_id,
                source,
            ) {
                let counter = expression["counter"].as_str()?;
                let index = self.player_index(player_id).ok()?;
                return Some(
                    self.state.players[index]
                        .counters
                        .get(counter)
                        .copied()
                        .unwrap_or(0),
                );
            }
        }
        if value_kind(expression) == Some("lifeTotal") {
            let player_id = numeric_evaluation::source_relative_numeric_player(
                &expression["player"],
                controller_id,
                source,
            )?;
            return self
                .player_index(player_id)
                .ok()
                .map(|index| self.state.players[index].life);
        }

        if value_kind(expression) == Some("countCards")
            && value_kind(&expression["zone"]) == Some("exile")
            && expression["zone"].get("linkedSource").is_some()
        {
            // A linked exile zone needs its source object; without one the
            // count is undefined rather than zero.
            let source = source?;
            let count = self
                .cards_exiled_with(source)
                .into_iter()
                .filter(|card| {
                    expression
                        .get("where")
                        .is_none_or(|filter| matches_card_filter(&card.definition, filter))
                })
                .count();
            return i32::try_from(count).ok();
        }

        if value_kind(expression) == Some("countTurnsTaken") {
            let player_id = match value_kind(&expression["player"]) {
                Some("abilityController") => controller_id,
                Some("controllerOf")
                    if matches!(
                        value_kind(&expression["player"]["object"]),
                        Some("self" | "abilitySource")
                    ) =>
                {
                    source.map_or(controller_id, |source| source.controller.as_str())
                }
                Some("ownerOf")
                    if matches!(
                        value_kind(&expression["player"]["object"]),
                        Some("self" | "abilitySource")
                    ) =>
                {
                    source?.owner.as_str()
                }
                _ => return None,
            };
            return Some(count_turns_taken(&self.state.events, player_id));
        }
        if value_kind(expression) == Some("countPermanents")
            && expression["excludeSource"].as_bool() == Some(true)
        {
            let count = self.numeric_expression(expression, controller_id)?;
            return self.exclude_current_source_from_count(
                count,
                source,
                false,
                |current, player_id| {
                    let player_in_scope = if expression["allPlayers"].as_bool() == Some(true) {
                        self.player_index(player_id)
                            .ok()
                            .is_some_and(|index| !self.state.players[index].has_lost)
                    } else {
                        player_id == controller_id
                    };
                    let ownership_matches = match expression["ownership"].as_str() {
                        Some("owned") => current.owner == controller_id,
                        Some("notOwned") => current.owner != controller_id,
                        _ => true,
                    };
                    player_in_scope
                        && ownership_matches
                        && self.permanent_state_matches(current, &expression["where"])
                },
            );
        }
        if matches!(
            value_kind(expression),
            Some("manaValueOf" | "powerOf" | "toughnessOf")
        ) && value_kind(&expression["object"]) == Some("cardExiledWithSource")
        {
            return self.linked_exiled_card_stat(value_kind(expression)?, source?);
        }
        if value_kind(expression) == Some("countCounters")
            && matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            )
        {
            let source = source?;
            // One kind, or every kind when the expression names none.
            let counter = expression["counter"].as_str();
            return self
                .permanent_position(&source.instance_id)
                .map(|(player_index, card_index)| {
                    numeric_quantities::counter_total(
                        &self.state.players[player_index].battlefield[card_index].counters,
                        counter,
                    )
                })
                .or_else(|| Some(numeric_quantities::counter_total(&source.counters, counter)));
        }
        if value_kind(expression) == Some("countAttachments")
            && matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            )
        {
            let source = source?;
            return Some(
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.attached_to.as_deref() == Some(source.instance_id.as_str())
                            && matches_card_filter(
                                object_predicate::DefinitionView::for_permanent(permanent),
                                &expression["where"],
                            )
                    })
                    .count() as i32,
            );
        }
        if matches!(value_kind(expression), Some("powerOf" | "toughnessOf"))
            && matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            )
        {
            let source = source?;
            return Some(if value_kind(expression) == Some("powerOf") {
                self.current_power(source)
            } else {
                self.current_toughness(source)
            });
        }
        self.numeric_expression(expression, controller_id)
    }

    pub(in crate::engine) fn numeric_expression_with_source_and_decisions(
        &self,
        expression: &Value,
        controller_id: &str,
        source: Option<&CardInstance>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<i32> {
        match value_kind(expression) {
            Some("negate") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["operand"],
                    controller_id,
                    source,
                    decisions,
                )
                .map(|value| value.saturating_neg()),
            Some("decisionResult") => expression["decisionId"]
                .as_str()
                .and_then(|decision_id| decisions.get(decision_id))
                .and_then(|value| {
                    value
                        .as_i64()
                        .and_then(|value| i32::try_from(value).ok())
                        .or_else(|| self.deferred_card_characteristic(value))
                }),
            Some("triggeringSpellManaValue") => decisions
                .get("triggeringSpellManaValue")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("triggeringSpellManaSpent") => decisions
                .get("triggeringSpellManaSpent")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("manaSpentToCastSource") => Some(mana_spent_from_cast_decisions(decisions)),
            Some("manaSpentToCast") => self.mana_spent_to_cast(expression, source, decisions),
            Some("kickCount") => Some(casting_cost::kick_count(
                expression,
                source,
                Some(decisions),
            )),
            Some("additionalCostPaymentCount") => Some(
                casting_cost::additional_cost_payment_count(source, Some(decisions)),
            ),
            Some("colorsOfManaSpentToCastSource") => {
                Some(mana_colors_spent_from_cast_decisions(decisions))
            }
            Some("countDecisionCardsMatching") => {
                let decision_id = expression["decisionId"].as_str()?;
                let count = decisions
                    .get(decision_id)?
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|instance_id| self.card_outside_battlefield(instance_id))
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .count();
                i32::try_from(count).ok()
            }
            Some("conditionalValue") => {
                let branch =
                    if self.condition_value(&expression["condition"], controller_id, decisions) {
                        &expression["ifTrue"]
                    } else {
                        &expression["ifFalse"]
                    };
                self.numeric_expression_with_source_and_decisions(
                    branch,
                    controller_id,
                    source,
                    decisions,
                )
            }
            Some("multiply") => self
                .numeric_expression_with_source_and_decisions(
                    expression.get("left").unwrap_or(&expression["value"]),
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    expression.get("right").unwrap_or(&expression["factor"]),
                    controller_id,
                    source,
                    decisions,
                ))
                .map(|(value, factor)| value.saturating_mul(factor)),
            Some("subtract") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["left"],
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    &expression["right"],
                    controller_id,
                    source,
                    decisions,
                ))
                .map(|(left, right)| left.saturating_sub(right)),
            Some("add") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["left"],
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    &expression["right"],
                    controller_id,
                    source,
                    decisions,
                ))
                .map(|(left, right)| left.saturating_add(right)),
            Some("divide") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["left"],
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    &expression["right"],
                    controller_id,
                    source,
                    decisions,
                ))
                .and_then(|(left, right)| divide_integer(left, right, &expression["round"])),
            _ => self.numeric_expression_with_source(expression, controller_id, source),
        }
    }
}

#[cfg(test)]
#[path = "bound_set_numeric_tests.rs"]
mod bound_set_numeric_tests;
