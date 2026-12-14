use super::super::*;

pub(in crate::oracle::canonical) fn lower_controller_library_search_effects(
    cursor: &mut OracleTokenCursor<'_>,
    search: &LibrarySearchEffectNode,
) -> MachineResult<Vec<Value>> {
    cursor.enter("lower.library-search.player");
    cursor.require(
        search.player == LocalPlayerReference::Controller,
        "the ability controller as the searching player",
    )?;
    lower_library_search_effects(cursor, search, controller())
}

/// The controller's search of a declared player's zones (`Search target
/// player's library ...`): `holder` is the lowered declared player, whose
/// zones are read; the controller chooses and the found cards move.
pub(in crate::oracle::canonical) fn lower_controller_search_of_holder(
    cursor: &mut OracleTokenCursor<'_>,
    search: &LibrarySearchEffectNode,
    holder: Value,
) -> MachineResult<Vec<Value>> {
    cursor.enter("lower.library-search.player");
    cursor.require(
        search.player == LocalPlayerReference::Controller,
        "the ability controller as the searching player",
    )?;
    lower_search_effects(cursor, search, controller(), holder)
}

/// Lowers the entire typed search contract for an explicitly resolved player.
/// Parent envelopes validate ownership; cardinality, reveal, binding and order
/// are properties of the search node and must survive every caller unchanged.
pub(in crate::oracle::canonical) fn lower_library_search_effects(
    cursor: &mut OracleTokenCursor<'_>,
    search: &LibrarySearchEffectNode,
    player: Value,
) -> MachineResult<Vec<Value>> {
    cursor.enter("lower.library-search.holder");
    cursor.require(
        search.origin.holder == SearchedPlayer::Searcher,
        "a search of the searching player's own zones; a declared holder is lowered by its program",
    )?;
    lower_search_effects(cursor, search, player.clone(), player)
}

/// `player` searches and receives the found cards; `holder` is the player
/// whose zones are searched and shuffled (CR 701.23a, 701.20a).
fn lower_search_effects(
    cursor: &mut OracleTokenCursor<'_>,
    search: &LibrarySearchEffectNode,
    player: Value,
    holder: Value,
) -> MachineResult<Vec<Value>> {
    cursor.enter("lower.library-search.cardinality");
    cursor.require(
        search.minimum <= search.maximum,
        "a search minimum no greater than its maximum",
    )?;
    // A typed count is read by the one choice of the found cards; a slot
    // search always has one literal card per slot.
    cursor.require(
        search.count.is_none() || search.slots.is_empty(),
        "a typed search count over one card phrase",
    )?;
    let typed_bounds =
        match &search.count {
            Some(count) => Some(lower_search_count_bounds(count).ok_or_else(|| {
                cursor.fail("a search count the shared numeric lowering represents")
            })?),
            None => None,
        };

    let binding = lower_collection_binding(search.binding);
    let filter = lower_card_object_predicate(&search.filter);
    // One choice, or one choice per slot (`a Forest card and a Plains
    // card`): the found cards are that choice's result or the slots' union.
    let slot_ids = (0..search.slots.len())
        .map(|index| format!("{binding}/slot{index}"))
        .collect::<Vec<_>>();
    let found_cards = search_found_cards(search);
    // `for all cards ...` (CR 701.23b): the matches of a searched public
    // zone are all found, as one choice whose size is their count; only the
    // hidden zones' matches are chosen freely. A slot search never says
    // `all`, and an `and/or` search chooses its zones itself.
    cursor.enter("lower.library-search.exhaustive");
    cursor.require(
        !search.exhaustive
            || (search.slots.is_empty()
                && search.shuffle_order != SearchShuffleOrder::IfLibrarySearched),
        "an exhaustive search over one card phrase and fixed searched zones",
    )?;
    let finish = |mut effects: Vec<Value>| {
        if search.reveal {
            effects.push(json!({
                "kind": "revealCards",
                "cards": found_cards.clone(),
            }));
        }
        effects
    };
    let found = |zones: &[CardZoneName]| {
        let (public_zones, chosen_zones) = if search.exhaustive {
            exhaustive_search_zones(zones)
        } else {
            (Vec::new(), zones.to_vec())
        };
        let zones = chosen_zones.as_slice();
        let effects = if search.slots.is_empty() {
            let mut effects = Vec::new();
            if !public_zones.is_empty() {
                let every_match = json!({
                    "kind": "countObjects",
                    "objects": searched_zone_cards(&holder, &public_zones, &filter),
                });
                // A search of public zones alone has only this choice.
                let id = if zones.is_empty() {
                    binding.clone()
                } else {
                    exhaustive_public_choice_id(&binding)
                };
                effects.push(json!({
                    "kind": "chooseCards",
                    "id": id,
                    "player": player.clone(),
                    "minimum": every_match.clone(),
                    "maximum": every_match,
                    "from": searched_zone_cards(&holder, &public_zones, &filter),
                }));
            }
            if zones.is_empty() {
                return finish(effects);
            }
            let mut choice = search_choice(search, &binding, &player, &holder, zones, &filter);
            if let Some((minimum, maximum)) = &typed_bounds {
                choice["minimum"] = minimum.clone();
                // `any number of` (CR 701.23a): every matching card of the
                // searched zones may be found; their count is the maximum.
                choice["maximum"] = maximum.clone().unwrap_or_else(|| {
                    json!({
                        "kind": "countObjects",
                        "objects": searched_zone_cards(&holder, zones, &filter),
                    })
                });
            }
            effects.push(choice);
            effects
        } else {
            search_slot_choices(search, &slot_ids, &player, &holder, zones)
        };
        finish(effects)
    };
    let record = json!({
        "kind": "recordLibrarySearch",
        "player": player.clone(),
        "cards": found_cards.clone(),
    });
    // The search ends at its selection: later ordinary actions of the
    // program reveal, move and shuffle (the shuffle is never inserted here).
    if search.destination == SearchDestination::Bound {
        cursor.enter("lower.library-search.bound-result");
        cursor.require(
            !search.reveal && search.shuffle_order == SearchShuffleOrder::ByHolderInstruction,
            "a bound search whose later actions reveal and shuffle",
        )?;
        let mut effects = found(&search.origin.zones);
        effects.push(record);
        return Ok(effects);
    }
    let move_effect = lower_search_move(cursor, search, found_cards.clone(), &player, &holder)?;
    let shuffle = json!({
        "kind": "shuffleZone",
        "zone": library(holder.clone()),
    });

    let mut effects = match search.shuffle_order {
        SearchShuffleOrder::MoveThenShuffle => {
            let mut effects = found(&search.origin.zones);
            effects.extend([move_effect, shuffle]);
            effects
        }
        SearchShuffleOrder::ShuffleThenMove => {
            let mut effects = found(&search.origin.zones);
            effects.push(json!({
                "kind": "shuffleZone",
                "zone": library(holder.clone()),
                "excludeCards": found_cards.clone(),
            }));
            // CR 401.4: several cards put on top of one library at once are
            // ordered by their owner, the searcher of its own library.
            let several = !search.slots.is_empty() || search.count.is_some() || search.maximum > 1;
            if search.destination == SearchDestination::LibraryTop && several {
                cursor.enter("lower.library-search.top-order");
                cursor.require(
                    search.origin.holder == SearchedPlayer::Searcher,
                    "the searcher's own library for an ordered library-top placement",
                )?;
                let order = format!("{binding}/order");
                effects.push(json!({
                    "kind": "chooseOrder",
                    "id": order,
                    "player": player.clone(),
                    "objects": found_cards.clone(),
                }));
                let mut ordered = move_effect;
                ordered["cards"] = decision_result(&order);
                ordered["order"] = json!({"kind": "decisionOrder", "decisionId": order});
                effects.push(ordered);
            } else {
                effects.push(move_effect);
            }
            effects
        }
        // The holder's own later instruction shuffles.
        SearchShuffleOrder::ByHolderInstruction => {
            let mut effects = found(&search.origin.zones);
            effects.push(move_effect);
            effects
        }
        // CR 701.23a: the searcher chooses the zones of `library and/or
        // graveyard`. Searching more zones never narrows the choice, so the
        // decision that matters is whether the library is searched: then the
        // choice reads every listed zone and the library is shuffled;
        // otherwise it reads the other zones and nothing is shuffled.
        SearchShuffleOrder::IfLibrarySearched => {
            cursor.enter("lower.library-search.conditional-shuffle");
            let other_zones = search
                .origin
                .zones
                .iter()
                .copied()
                .filter(|zone| *zone != CardZoneName::Library)
                .collect::<Vec<_>>();
            cursor.require(
                !other_zones.is_empty() && other_zones.len() < search.origin.zones.len(),
                "a search of the library and at least one other zone",
            )?;
            let mut with_library = found(&search.origin.zones);
            with_library.extend([move_effect.clone(), shuffle, record]);
            let mut without_library = found(&other_zones);
            without_library.push(move_effect);
            return Ok(vec![json!({
                "kind": "chooseOneEffect",
                "player": player,
                "options": [
                    {"label": "Search your library", "effects": with_library},
                    {"label": "Don't search your library", "effects": without_library},
                ],
            })]);
        }
    };
    effects.push(record);
    Ok(effects)
}

/// The bounds of a typed search count (`up to X`, `that many`, `any number
/// of`): the shared target-count amounts. An unbounded maximum is `None`;
/// the choice then counts the matching cards of the searched zones.
fn lower_search_count_bounds(count: &TargetCount) -> Option<(Value, Option<Value>)> {
    let maximum = match &count.maximum {
        TargetCountBound::Amount(maximum) => Some(lower_target_count_amount(maximum)?),
        TargetCountBound::Unbounded => None,
    };
    Some((lower_target_count_amount(&count.minimum)?, maximum))
}

/// Every card of the searched zones that matches the search's card phrase:
/// the population an unbounded search may find.
fn searched_zone_cards(holder: &Value, zones: &[CardZoneName], filter: &Value) -> Value {
    let zone_cards = |zone: &CardZoneName| {
        let mut cards = json!({
            "kind": "cardsInZone",
            "zone": {"kind": zone.ir_name(), "player": holder.clone()},
        });
        if !filter.is_null() {
            cards["where"] = filter.clone();
        }
        cards
    };
    match zones {
        [zone] => zone_cards(zone),
        zones => json!({
            "kind": "union",
            "sets": zones.iter().map(zone_cards).collect::<Vec<_>>(),
        }),
    }
}

/// The searched zones of an exhaustive search (CR 701.23b), split into the
/// public zones whose every match is found and the hidden zones whose
/// matches the searcher may leave unfound (CR 400.2). Each keeps the
/// written order.
fn exhaustive_search_zones(zones: &[CardZoneName]) -> (Vec<CardZoneName>, Vec<CardZoneName>) {
    zones
        .iter()
        .copied()
        .partition(|zone| matches!(zone, CardZoneName::Graveyard | CardZoneName::Exile))
}

/// The id of the forced choice of every public-zone match of an exhaustive
/// search, derived from the search's own binding.
fn exhaustive_public_choice_id(binding: &str) -> String {
    format!("{binding}/public")
}

/// The cards one search found: its choice's result, or the union of its
/// slot choices (`a Forest card and a Plains card`). An exhaustive search
/// through a public zone found that zone's matches too.
fn search_found_cards(search: &LibrarySearchEffectNode) -> Value {
    let binding = lower_collection_binding(search.binding);
    let (public_zones, hidden_zones) = exhaustive_search_zones(&search.origin.zones);
    if search.exhaustive && !public_zones.is_empty() && !hidden_zones.is_empty() {
        json!({
            "kind": "union",
            "sets": [
                decision_result(&exhaustive_public_choice_id(&binding)),
                decision_result(&binding),
            ],
        })
    } else if search.slots.is_empty() {
        decision_result(&binding)
    } else {
        json!({
            "kind": "union",
            "sets": (0..search.slots.len())
                .map(|index| decision_result(&format!("{binding}/slot{index}")))
                .collect::<Vec<_>>(),
        })
    }
}

/// The static upper bound on how many cards a search finds, when its count
/// is literal: one card per slot, or the literal maximum.
fn search_found_maximum(search: &LibrarySearchEffectNode) -> Option<i64> {
    if !search.slots.is_empty() {
        return i64::try_from(search.slots.len()).ok();
    }
    match &search.count {
        None => Some(i64::from(search.maximum)),
        Some(count) => match &count.maximum {
            TargetCountBound::Amount(NumericExpression::Atom(NumericAtom::Integer(value))) => {
                Some(*value)
            }
            _ => None,
        },
    }
}

/// The player a `PLAYER may search their library ...` permission names:
/// the controller, the controller of a target this program declared earlier
/// (`Destroy target land. Its controller may search ...`, read by last known
/// information once it left, CR 608.2h), or a player the binding
/// environment bound (`That player may search ...`). `None` for any other
/// reference: it has no lowering here and the caller fails explicitly.
pub(in crate::oracle::canonical) fn optional_search_player(
    search: &LibrarySearchEffectNode,
    target_bindings: &[(TargetBinding, String)],
    player_bindings: &[(PlayerTargetBinding, String)],
) -> Option<Value> {
    match search.player {
        LocalPlayerReference::Controller => Some(controller()),
        LocalPlayerReference::ControllerOf(binding) => target_bindings
            .iter()
            .find(|(declared, _)| *declared == binding)
            .map(|(_, id)| json!({"kind": "controllerOf", "object": chosen_target(id)})),
        LocalPlayerReference::Bound(reference) => {
            bound_player_reference_value(reference, target_bindings, player_bindings)
        }
        LocalPlayerReference::ControllerOfQualified(_) => None,
    }
}

/// After a search that ends at its selection, its found cards become the
/// observed card collection of the program (CR 608.2c): `it`, `that card`,
/// `them`, `those cards` and `the rest` of the following ordinary actions
/// read exactly those identities. A searched library is shuffled only by a
/// later written instruction (`then shuffle`, `Then that player
/// shuffles.`), of this sentence group or of a later step of the program;
/// a search without one is refused, never silently shuffled.
///
/// A search that moves its found cards itself into a hand, a graveyard or
/// exile (`search ..., exile that card, then shuffle. You may cast that
/// card`) publishes the same found cards, located in that zone (CR 400.7):
/// one observation whether the move is the search's destination or a later
/// ordinary action. A battlefield or library-top destination publishes
/// nothing here: the entered permanents and the reordered library keep
/// their own antecedent contracts.
pub(in crate::oracle::canonical) fn observe_bound_library_search(
    cursor: &mut OracleTokenCursor<'_>,
    collections: &mut CardCollectionMemory,
    search: &LibrarySearchEffectNode,
    later: super::card_action::LaterLibraryShuffles,
    performed: bool,
) -> MachineResult<()> {
    match search.destination {
        SearchDestination::Bound => {}
        SearchDestination::Zone(
            zone @ (CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Exile),
        ) => {
            collections.observe_relocated_searched_cards(
                search_found_cards(search),
                search_found_maximum(search),
                zone,
            );
            return Ok(());
        }
        SearchDestination::Zone(_)
        | SearchDestination::Battlefield { .. }
        | SearchDestination::LibraryTop => return Ok(()),
    }
    cursor.enter("lower.library-search.bound-result.shuffle");
    // The searcher's own library is shuffled only by a shuffle of that
    // library (`then shuffle`), not by another player's (CR 701.23a). The
    // later steps' `controller` library is the searcher's only when the
    // controller searches.
    let later_steps = collections.later_step_shuffles_library();
    let shuffled = if matches!(search.origin.holder, SearchedPlayer::Searcher) {
        later.controller
            || (if performed {
                later_steps.any
            } else {
                later_steps.controller
            })
    } else {
        later.any || later_steps.any
    };
    // The controller's own search whose `the rest` the searcher moves out
    // of the library leaves no unfound card there to shuffle.
    let own_search = matches!(search.origin.holder, SearchedPlayer::Searcher)
        && search.player == LocalPlayerReference::Controller
        && !performed;
    let emptied = own_search && later.rest_leaves_library;
    cursor.require(
        !search.origin.zones.contains(&CardZoneName::Library) || shuffled || emptied,
        "a later instruction that shuffles the searched library (CR 701.23a)",
    )?;
    if own_search && search.slots.is_empty() && !search.exhaustive {
        collections.observe_searched_cards_in_pool(
            search_found_cards(search),
            search_found_maximum(search),
            searched_zone_cards(&controller(), &search.origin.zones, &Value::Null),
        );
    } else {
        collections
            .observe_searched_cards(search_found_cards(search), search_found_maximum(search));
    }
    Ok(())
}

/// Whether an action moves `the rest` of the observed collection to a zone
/// other than a library (`exile the rest`, `put the rest into your
/// graveyard`).
pub(in crate::oracle::canonical) fn effect_moves_rest_out_of_library(
    effect: &LocalEffectNode,
) -> bool {
    matches!(
        effect,
        LocalEffectNode::CardAction(CardActionNode::Move {
            cards: CardOperandNode::Reference(CardCollectionReferenceNode::Remainder),
            destination,
        }) if destination.zone != CardZoneName::Library
    )
}

/// Whether an action of the program shuffles a library: `shuffle`, a
/// player's own `shuffles`, a `shuffle ... into` move, or such an action
/// inside an optional block.
pub(in crate::oracle::canonical) fn effect_shuffles_a_library(effect: &LocalEffectNode) -> bool {
    match effect {
        LocalEffectNode::CardAction(CardActionNode::Shuffle { .. }) => true,
        LocalEffectNode::CardAction(CardActionNode::Move { destination, .. }) => {
            destination.shuffle
        }
        LocalEffectNode::Performed(performed) => effect_shuffles_a_library(&performed.effect),
        LocalEffectNode::OptionalSequence(body) => {
            body.effects.iter().any(effect_shuffles_a_library)
        }
        _ => false,
    }
}

/// Whether an action shuffles the controller's own library: `shuffle`
/// (`shuffle your library`), or a `shuffle ... into your library` move. An
/// action another player performs shuffles that player's library.
///
/// `shuffle CARDS into your library` is lowered to each card's owner's
/// library (CR 400.3). When the shuffled cards are read from the program's
/// observed collection (`that card`, `one of those cards`, `those QUERY
/// cards`), that collection is the cards the search found in the searcher's
/// own library, so their owner's library is the searched one. A shuffled
/// target or other object names no such library.
pub(in crate::oracle::canonical) fn effect_shuffles_controller_library(
    effect: &LocalEffectNode,
) -> bool {
    match effect {
        LocalEffectNode::CardAction(CardActionNode::Shuffle { owner }) => {
            *owner == LocalPlayerReference::Controller
        }
        LocalEffectNode::CardAction(CardActionNode::Move { cards, destination }) => {
            destination.shuffle
                && match destination.owner {
                    CardMoveOwnerNode::Player(LocalPlayerReference::Controller) => true,
                    CardMoveOwnerNode::EachCardOwner => matches!(
                        cards,
                        CardOperandNode::Reference(_)
                            | CardOperandNode::Selection(_)
                            | CardOperandNode::RestatedAntecedent { .. }
                    ),
                    CardMoveOwnerNode::Player(_) => false,
                }
        }
        // `each player shuffles`: every player, the controller among them,
        // shuffles their own library (CR 101.4).
        // `each player who searched their library this way shuffles`: every
        // player who performed the preceding population instruction, each
        // searcher among them, shuffles their own library (CR 608.2c).
        LocalEffectNode::Performed(performed) => {
            (performer_is_every_player(&performed.performer)
                || performer_is_every_performing_player(&performed.performer))
                && effect_shuffles_controller_library(&performed.effect)
        }
        LocalEffectNode::OptionalSequence(body) => {
            body.effects.iter().any(effect_shuffles_controller_library)
        }
        _ => false,
    }
}

/// `each player`: a performer whose population is every player, so each
/// player's own action reaches every library, the searcher's included.
pub(in crate::oracle::canonical) fn performer_is_every_player(performer: &PerformerNode) -> bool {
    matches!(
        performer,
        PerformerNode::Population {
            players: PlayerSetReferenceNode::EachPlayer,
            excluding_controller: false,
        }
    )
}

/// `each player who does|searched ... this way`: every player of the whole
/// population who performed the preceding population instruction.
pub(in crate::oracle::canonical) fn performer_is_every_performing_player(
    performer: &PerformerNode,
) -> bool {
    let PerformerNode::FilteredPopulation(query) = performer else {
        return false;
    };
    query.players == PlayerSetReferenceNode::EachPlayer
        && !query.excluding_controller
        && query.except.is_none()
        && !query.unique
        && matches!(
            query.predicate,
            Some(PlayerRelativePredicate::Performance {
                performed: true,
                ..
            })
        )
}

/// One choice of the found cards among the searched zones (CR 701.23a): the
/// library alone keeps its candidate set; several zones are one union of the
/// shared card-zone query; one other zone is that zone's query.
fn search_choice(
    search: &LibrarySearchEffectNode,
    binding: &str,
    player: &Value,
    holder: &Value,
    zones: &[CardZoneName],
    filter: &Value,
) -> Value {
    let mut choice = json!({
        "kind": "chooseCards",
        "id": binding,
        "player": player.clone(),
        "minimum": i64::from(search.minimum),
        "maximum": i64::from(search.maximum),
    });
    let zone_query = |zone: &CardZoneName| {
        json!({
            "kind": "cardsInZone",
            "zone": {"kind": zone.ir_name(), "player": holder.clone()},
            "where": filter.clone(),
        })
    };
    match zones {
        [CardZoneName::Library] => {
            choice["candidates"] = json!({
                "kind": "cards",
                "zone": library(holder.clone()),
                "where": filter.clone(),
            });
        }
        [zone] => choice["from"] = zone_query(zone),
        zones => {
            choice["from"] = json!({
                "kind": "union",
                "sets": zones.iter().map(zone_query).collect::<Vec<_>>(),
            });
        }
    }
    choice
}

/// One choice per slot of `a Forest card and a Plains card` (CR 701.23a):
/// each slot finds at most one card of its own phrase among the searched
/// zones' cards that no earlier slot chose, so one card never fills two
/// slots. A hidden-zone search may find nothing for a slot.
fn search_slot_choices(
    search: &LibrarySearchEffectNode,
    slot_ids: &[String],
    player: &Value,
    holder: &Value,
    zones: &[CardZoneName],
) -> Vec<Value> {
    search
        .slots
        .iter()
        .zip(slot_ids)
        .enumerate()
        .map(|(index, (slot, id))| {
            let filter = lower_card_object_predicate(slot);
            let zone_query = |zone: &CardZoneName| {
                json!({
                    "kind": "cardsInZone",
                    "zone": {"kind": zone.ir_name(), "player": holder.clone()},
                    "where": filter.clone(),
                })
            };
            let mut candidates = match zones {
                [zone] => zone_query(zone),
                zones => json!({
                    "kind": "union",
                    "sets": zones.iter().map(zone_query).collect::<Vec<_>>(),
                }),
            };
            if index > 0 {
                candidates = json!({
                    "kind": "setDifference",
                    "left": candidates,
                    "right": {
                        "kind": "union",
                        "sets": slot_ids[..index]
                            .iter()
                            .map(|earlier| decision_result(earlier))
                            .collect::<Vec<_>>(),
                    },
                });
            }
            json!({
                "kind": "chooseCards",
                "id": id,
                "player": player.clone(),
                "minimum": 0,
                "maximum": 1,
                "from": candidates,
            })
        })
        .collect()
}

/// The move of the found cards to the search destination.
fn lower_search_move(
    cursor: &mut OracleTokenCursor<'_>,
    search: &LibrarySearchEffectNode,
    cards: Value,
    player: &Value,
    holder: &Value,
) -> MachineResult<Value> {
    Ok(json!({
        "kind": "moveCards",
        "cards": cards,
        "to": match search.destination {
            SearchDestination::Battlefield { tapped } => json!({
                "kind": "battlefield",
                "player": player.clone(),
                "tapped": tapped,
            }),
            SearchDestination::Zone(zone) => {
                cursor.enter("lower.library-search.destination-zone");
                cursor.require(
                    matches!(
                        zone,
                        CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Exile
                    ),
                    "a proved hand, graveyard or exile search destination zone",
                )?;
                if zone == CardZoneName::Exile {
                    // Exile is the cards' owners' (CR 406.2): the holder's.
                    json!({"kind":"exile", "player":holder.clone(), "faceDown":false})
                } else {
                    json!({"kind":zone.ir_name(), "player":player.clone()})
                }
            },
            SearchDestination::LibraryTop => json!({
                "kind": "library",
                "player": player.clone(),
                "position": "top",
            }),
            SearchDestination::Bound => {
                return Err(
                    cursor.fail("a search destination; a bound result moves by later actions")
                );
            }
        },
    }))
}

#[cfg(test)]
#[path = "library_search_move_tests.rs"]
mod tests;
