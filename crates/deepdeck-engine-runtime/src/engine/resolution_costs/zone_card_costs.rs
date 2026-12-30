//! Resolution-time costs paid with the payer's graveyard and library cards
//! (CR 118.3, 608.2c): the keyword actions `collect evidence N` (CR
//! 701.59a) and `forage` (CR 701.61a), `mill N cards` (CR 701.13a), `exile
//! the top QUALITY card of your graveyard` (CR 404.2), `discard their
//! hand` (CR 701.9a) and `put N cards from
//! your graveyard on the top|bottom of your library` (CR 401.4).
//!
//! Each cost reuses the typed shape the activation cost schema already
//! pays (`keyword_actions.rs`, `chosen_object_costs.rs`); this module only
//! offers its payments while an ability resolves and commits the chosen one.
//! A cost without a legal payment offers none, so the enclosing optional or
//! `unless` program observes it unpaid; it is never treated as free.
use super::asked_objects::{asked_objects_option, cost_object_choice};
use super::*;

/// The prepared choice key of each payment this module offers.
pub(super) const TOTAL_MANA_VALUE_EXILE: &str = "costExileTotalManaValueCards";
pub(super) const FORAGE_PAYMENT: &str = "costForage";
const MILL_PAYMENT: &str = "costMillCards";
const GRAVEYARD_TOP_EXILE: &str = "costExileGraveyardTopCard";
const HAND_DISCARD: &str = "costDiscardHand";
pub(super) const LIBRARY_PUT: &str = "costPutCardsInLibrary";

/// CR 701.61a: forage exiles exactly three graveyard cards.
const FORAGE_EXILE_COUNT: usize = 3;
/// The cards one resolution cost may put into a library, each order offered.
const MAX_LIBRARY_COST_CARDS: i32 = 4;

/// Only the listed fields: an unknown field is a shape this module does
/// not pay, never ignored.
fn fields_within(cost: &Value, allowed: &[&str]) -> bool {
    cost.as_object()
        .is_some_and(|fields| fields.keys().all(|key| allowed.contains(&key.as_str())))
}

/// `where`: absent or `null` (any card), or a supported card predicate.
fn card_selector_supported(cost: &Value) -> bool {
    cost.get("where")
        .is_none_or(|filter| filter.is_null() || card_filter_supported(filter))
}

/// `Some(supported)` for the zone-card costs this module pays at
/// resolution, `None` for any other cost kind.
pub(super) fn zone_card_cost_supported(cost: &Value) -> Option<bool> {
    match value_kind(cost) {
        Some("exileCardsWithTotalManaValue") => Some(
            integer_value(&cost["minimum"]).is_some_and(|minimum| minimum > 0)
                && card_selector_supported(cost)
                && cost
                    .get("namedAction")
                    .is_none_or(|action| action.as_str() == Some("collectEvidence"))
                && fields_within(cost, &["kind", "minimum", "where", "namedAction"]),
        ),
        Some("forage" | "discardHand") => Some(fields_within(cost, &["kind"])),
        Some("millCards") => Some(
            integer_value(&cost["count"]).is_some_and(|count| (1..=64).contains(&count))
                && fields_within(cost, &["kind", "count"]),
        ),
        Some("exileTopMatchingGraveyardCard") => Some(
            cost.get("where").is_some()
                && card_selector_supported(cost)
                && fields_within(cost, &["kind", "where"]),
        ),
        Some("putCardsInLibrary") => Some(
            cost["zone"].as_str() == Some("graveyard")
                && matches!(cost["position"].as_str(), Some("top" | "bottom"))
                && integer_value(&cost["count"])
                    .is_some_and(|count| (1..=MAX_LIBRARY_COST_CARDS).contains(&count))
                && cost.get("where").is_some()
                && card_selector_supported(cost)
                && fields_within(cost, &["kind", "zone", "count", "where", "position"]),
        ),
        _ => None,
    }
}

/// The resource a zone-card cost consumes inside a cost sequence. Forage
/// may consume either the graveyard or a Food: it is never a part of a
/// sequence (`decode_sequence` refuses it).
pub(super) fn zone_card_cost_resource(cost: &Value) -> Option<CostResource> {
    match value_kind(cost) {
        Some("exileCardsWithTotalManaValue" | "exileTopMatchingGraveyardCard") => {
            Some(CostResource::Graveyard)
        }
        Some("putCardsInLibrary") => Some(CostResource::Graveyard),
        Some("millCards") => Some(CostResource::Library),
        Some("discardHand") => Some(CostResource::Hand),
        _ => None,
    }
}

fn zone_cost_option(
    source: &StackObject,
    player_id: &str,
    suffix: &str,
    label: String,
    key: &str,
    choice: Value,
) -> LegalAction {
    LegalAction {
        id: format!("resolutionCost:{}:{suffix}", source.id),
        kind: ActionKind::ChooseResolution,
        player_id: player_id.to_string(),
        label,
        card_instance_id: Some(source.card.instance_id.clone()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([(key.to_string(), choice)]),
        // Cards used to pay a cost are never Magic targets.
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    }
}

fn id_list(ids: &[String]) -> Value {
    Value::Array(ids.iter().cloned().map(Value::String).collect())
}

fn declared_ids(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

fn distinct(ids: &[String]) -> bool {
    ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
}

/// Every order of every `count`-card selection (CR 401.4: the owner orders
/// cards put into a library together), bounded.
fn ordered_selections(ids: &[String], count: usize, maximum: usize) -> Vec<Vec<String>> {
    fn permute(
        selection: &mut Vec<String>,
        start: usize,
        out: &mut Vec<Vec<String>>,
        maximum: usize,
    ) {
        if out.len() >= maximum {
            return;
        }
        if start == selection.len() {
            out.push(selection.clone());
            return;
        }
        for index in start..selection.len() {
            selection.swap(start, index);
            permute(selection, start + 1, out, maximum);
            selection.swap(start, index);
        }
    }
    let mut out = Vec::new();
    for mut selection in GameEngine::resolution_selections(ids, count, maximum) {
        permute(&mut selection, 0, &mut out, maximum);
        if out.len() >= maximum {
            break;
        }
    }
    out
}

impl GameEngine {
    /// The payer's graveyard cards matching the cost's `where`, oldest first.
    fn zone_cost_graveyard_cards(
        &self,
        player_index: usize,
        cost: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<(String, i32)> {
        let filter = cost.get("where").filter(|filter| !filter.is_null());
        self.state.players[player_index]
            .graveyard
            .iter()
            .filter(|card| {
                filter.is_none_or(|filter| self.card_matches_target_filter(card, filter, decisions))
            })
            .map(|card| (card.instance_id.clone(), mana_value(&card.definition)))
            .collect()
    }

    /// The latest card put into the payer's graveyard that matches `where`
    /// (CR 404.2: a graveyard keeps its order; its top is its last card).
    fn zone_cost_graveyard_top(
        &self,
        player_index: usize,
        cost: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<String> {
        let filter = cost.get("where").filter(|filter| !filter.is_null());
        self.state.players[player_index]
            .graveyard
            .iter()
            .rev()
            .find(|card| {
                filter.is_none_or(|filter| self.card_matches_target_filter(card, filter, decisions))
            })
            .map(|card| card.instance_id.clone())
    }

    /// Every way to pay a zone-card cost; empty when it has none, or for a
    /// cost kind this module does not pay.
    pub(super) fn prepare_zone_card_cost_options(
        &self,
        cost: &Value,
        player_id: &str,
        source: &StackObject,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<LegalAction>, EngineError> {
        if zone_card_cost_supported(cost).is_none() {
            return Ok(Vec::new());
        }
        if zone_card_cost_supported(cost) != Some(true) {
            return Err(EngineError::new(
                "unsupported resolution zone-card cost shape",
            ));
        }
        let player_index = self.player_index(player_id)?;
        let option = |suffix: String, label: String, key: &str, choice: Value| {
            zone_cost_option(source, player_id, &suffix, label, key, choice)
        };
        let options = match value_kind(cost) {
            Some("exileCardsWithTotalManaValue") => {
                let minimum = integer_value(&cost["minimum"]).unwrap_or(i32::MAX);
                let cards = self.zone_cost_graveyard_cards(player_index, cost, decisions);
                let minimal =
                    super::super::keyword_actions::every_minimal_total_mana_value_selection(
                        &cards, minimum,
                    );
                let selections = if let Some(minimal) = minimal {
                    minimal
                } else {
                    let choice = cost_object_choice(
                        cards.iter().map(|(id, _)| id.clone()).collect(),
                        1,
                        cards.len(),
                        vec![SelectionConstraint::TotalAtLeast {
                            property: "manaValue".to_string(),
                            value: minimum,
                            values: cards.into_iter().collect(),
                        }],
                        format!("Exile cards with total mana value {minimum}+"),
                    );
                    match choice.sets(SetOrder::FewestFirst) {
                        ObjectSets::Listed(selections) => selections,
                        ObjectSets::Asked => {
                            return Ok(vec![asked_objects_option(source, player_id, &choice)]);
                        }
                    }
                };
                selections
                    .into_iter()
                    .enumerate()
                    .map(|(index, selection)| {
                        option(
                            format!("totalManaValue:{index}"),
                            format!(
                                "Exile {} card(s) with total mana value {minimum}+",
                                selection.len()
                            ),
                            TOTAL_MANA_VALUE_EXILE,
                            id_list(&selection),
                        )
                    })
                    .collect()
            }
            Some("forage") => {
                let graveyard = self.state.players[player_index]
                    .graveyard
                    .iter()
                    .map(|card| card.instance_id.clone())
                    .collect::<Vec<_>>();
                let choice = cost_object_choice(
                    graveyard,
                    FORAGE_EXILE_COUNT,
                    FORAGE_EXILE_COUNT,
                    Vec::new(),
                    "Forage: exile three cards from your graveyard".to_string(),
                );
                let (selections, asked) = match choice.sets(SetOrder::FewestFirst) {
                    ObjectSets::Listed(selections) => (selections, None),
                    ObjectSets::Asked => (
                        Vec::new(),
                        Some(asked_objects_option(source, player_id, &choice)),
                    ),
                };
                let mut options = selections
                    .into_iter()
                    .enumerate()
                    .map(|(index, selection)| {
                        option(
                            format!("forageExile:{index}"),
                            "Forage: exile three cards from your graveyard".to_string(),
                            FORAGE_PAYMENT,
                            json!({ "exile": id_list(&selection) }),
                        )
                    })
                    .collect::<Vec<_>>();
                options.extend(asked);
                options.extend(
                    self.controlled_food_ids(player_id)
                        .into_iter()
                        .filter(|food| {
                            self.permanent_position(food).is_some_and(|(owner, index)| {
                                self.permanent_can_be_sacrificed(
                                    &self.state.players[owner].battlefield[index],
                                )
                            })
                        })
                        .map(|food| {
                            option(
                                format!("forageSacrifice:{food}"),
                                "Forage: sacrifice a Food".to_string(),
                                FORAGE_PAYMENT,
                                json!({ "sacrifice": food }),
                            )
                        }),
                );
                options
            }
            // CR 701.9a: every card in the hand; an empty hand is discarded
            // by discarding nothing, so the cost is always payable.
            Some("discardHand") => vec![option(
                "discardHand".to_string(),
                format!(
                    "Discard your hand ({} card(s))",
                    self.state.players[player_index].hand.len()
                ),
                HAND_DISCARD,
                json!(true),
            )],
            // CR 701.13b: a player can't mill more cards than their library
            // holds, so a short library can't pay the cost (CR 118.3).
            Some("millCards") => {
                let count = integer_value(&cost["count"]).unwrap_or(0);
                if usize::try_from(count).is_ok_and(|count| {
                    count > 0 && self.state.players[player_index].library.len() >= count
                }) {
                    vec![option(
                        "mill".to_string(),
                        format!("Mill {count} card(s)"),
                        MILL_PAYMENT,
                        json!(count),
                    )]
                } else {
                    Vec::new()
                }
            }
            Some("exileTopMatchingGraveyardCard") => self
                .zone_cost_graveyard_top(player_index, cost, decisions)
                .map(|card| {
                    option(
                        format!("graveyardTop:{card}"),
                        "Exile the top matching card of your graveyard".to_string(),
                        GRAVEYARD_TOP_EXILE,
                        json!(card),
                    )
                })
                .into_iter()
                .collect(),
            Some("putCardsInLibrary") => {
                let count = integer_value(&cost["count"])
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let cards = self
                    .zone_cost_graveyard_cards(player_index, cost, decisions)
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect::<Vec<_>>();
                let position = cost["position"].as_str().unwrap_or("bottom");
                let ordered = ordered_selections(&cards, count, MAX_DECLARATION_OPTIONS + 1);
                if ordered.len() > MAX_DECLARATION_OPTIONS {
                    let choice = cost_object_choice(
                        cards,
                        count,
                        count,
                        Vec::new(),
                        format!(
                            "Put {count} card(s) from your graveyard on the {position} of your library, in the order chosen"
                        ),
                    );
                    return Ok(vec![asked_objects_option(source, player_id, &choice)]);
                }
                ordered
                    .into_iter()
                    .enumerate()
                    .map(|(index, selection)| {
                        option(
                            format!("library:{index}"),
                            format!(
                                "Put {count} card(s) from your graveyard on the {position} of your library"
                            ),
                            LIBRARY_PUT,
                            id_list(&selection),
                        )
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        Ok(options)
    }

    /// Commits the chosen payment of a zone-card cost after revalidating it
    /// against the current zones. `false` for any other cost kind.
    pub(super) fn commit_zone_card_cost_payment(
        &mut self,
        cost: &Value,
        payment: &LegalAction,
        source: &StackObject,
        decisions: &BTreeMap<String, Value>,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<bool, EngineError> {
        if zone_card_cost_supported(cost) != Some(true) {
            return Ok(false);
        }
        if payment.kind != ActionKind::ChooseResolution
            || payment.card_instance_id.as_deref() != Some(source.card.instance_id.as_str())
            || !payment.targets.is_empty()
        {
            return Err(EngineError::new("invalid prepared zone-card cost payment"));
        }
        let player_id = payment.player_id.clone();
        let player_index = self.player_index(&player_id)?;
        match value_kind(cost) {
            Some("exileCardsWithTotalManaValue") => {
                let minimum = integer_value(&cost["minimum"])
                    .ok_or_else(|| EngineError::new("collect evidence cost has no amount"))?;
                let selected = declared_ids(
                    payment
                        .decisions
                        .get(TOTAL_MANA_VALUE_EXILE)
                        .unwrap_or(&Value::Null),
                );
                let values = self.zone_cost_graveyard_cards(player_index, cost, decisions);
                let mut total = 0;
                for id in &selected {
                    total += values
                        .iter()
                        .find(|(candidate, _)| candidate == id)
                        .map(|(_, value)| *value)
                        .ok_or_else(|| {
                            EngineError::new("a prepared evidence card left the payer's graveyard")
                        })?;
                }
                if selected.is_empty() || total < minimum || !distinct(&selected) {
                    return Err(EngineError::new(
                        "the prepared evidence no longer reaches the required total mana value",
                    ));
                }
                self.exile_graveyard_cards_as_cost(player_index, &selected)?;
                self.enqueue_cards_left_graveyard_triggers(&player_id, &selected);
                // CR 701.59a: the named keyword action was performed.
                if cost["namedAction"].as_str() == Some("collectEvidence") {
                    self.record_event(
                        "evidenceCollected",
                        Some(player_id.clone()),
                        Some(source.card.instance_id.clone()),
                        json!({ "amount": minimum, "cards": selected, "totalManaValue": total }),
                    );
                }
            }
            Some("forage") => {
                let choice = payment
                    .decisions
                    .get(FORAGE_PAYMENT)
                    .cloned()
                    .unwrap_or(Value::Null);
                if let Some(food) = choice["sacrifice"].as_str() {
                    let payable = self
                        .controlled_food_ids(&player_id)
                        .iter()
                        .any(|id| id == food)
                        && self.permanent_position(food).is_some_and(|(owner, index)| {
                            self.permanent_can_be_sacrificed(
                                &self.state.players[owner].battlefield[index],
                            )
                        });
                    if !payable {
                        return Err(EngineError::new(
                            "the prepared Food can no longer be sacrificed to forage",
                        ));
                    }
                    let food = food.to_string();
                    self.sacrifice_permanent_as_cost(
                        &player_id,
                        &source.card.instance_id,
                        &food,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?;
                } else {
                    let selected = declared_ids(&choice["exile"]);
                    let graveyard = &self.state.players[player_index].graveyard;
                    if selected.len() != FORAGE_EXILE_COUNT
                        || !distinct(&selected)
                        || !selected
                            .iter()
                            .all(|id| graveyard.iter().any(|card| &card.instance_id == id))
                    {
                        return Err(EngineError::new(
                            "forage requires exiling three cards from the payer's graveyard",
                        ));
                    }
                    self.exile_graveyard_cards_as_cost(player_index, &selected)?;
                    self.enqueue_cards_left_graveyard_triggers(&player_id, &selected);
                }
                // CR 701.61a: the payer foraged.
                self.record_event(
                    "foraged",
                    Some(player_id.clone()),
                    Some(source.card.instance_id.clone()),
                    choice,
                );
            }
            Some("millCards") => {
                let count = payment
                    .decisions
                    .get(MILL_PAYMENT)
                    .and_then(Value::as_i64)
                    .and_then(|count| usize::try_from(count).ok())
                    .filter(|count| {
                        Some(*count as i64) == integer_value(&cost["count"]).map(i64::from)
                    })
                    .ok_or_else(|| EngineError::new("invalid prepared mill payment"))?;
                if self.state.players[player_index].library.len() < count {
                    return Err(EngineError::new(
                        "the payer's library can no longer pay the mill cost",
                    ));
                }
                self.mill_cards_with(
                    &player_id,
                    count,
                    Some(&player_id),
                    replacement_pipeline::reborrow_chooser(&mut provider),
                )?;
            }
            Some("discardHand") => {
                if payment.decisions.get(HAND_DISCARD) != Some(&json!(true)) {
                    return Err(EngineError::new("invalid prepared hand discard payment"));
                }
                let hand = self.state.players[player_index]
                    .hand
                    .iter()
                    .map(|card| card.instance_id.clone())
                    .collect::<Vec<_>>();
                for instance_id in hand {
                    self.discard_card_as_cost_with(
                        &player_id,
                        &instance_id,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?;
                }
            }
            Some("exileTopMatchingGraveyardCard") => {
                let chosen = payment
                    .decisions
                    .get(GRAVEYARD_TOP_EXILE)
                    .and_then(Value::as_str)
                    .ok_or_else(|| EngineError::new("prepared graveyard exile has no card"))?
                    .to_string();
                // The top matching card must still be the prepared one.
                if self
                    .zone_cost_graveyard_top(player_index, cost, decisions)
                    .as_deref()
                    != Some(chosen.as_str())
                {
                    return Err(EngineError::new(
                        "the prepared card is no longer the top matching graveyard card",
                    ));
                }
                self.exile_graveyard_cards_as_cost(player_index, std::slice::from_ref(&chosen))?;
                self.enqueue_cards_left_graveyard_triggers(
                    &player_id,
                    std::slice::from_ref(&chosen),
                );
            }
            Some("putCardsInLibrary") => {
                let selected =
                    declared_ids(payment.decisions.get(LIBRARY_PUT).unwrap_or(&Value::Null));
                let count = integer_value(&cost["count"])
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let matching = self.zone_cost_graveyard_cards(player_index, cost, decisions);
                if selected.len() != count
                    || !distinct(&selected)
                    || !selected
                        .iter()
                        .all(|id| matching.iter().any(|(candidate, _)| candidate == id))
                {
                    return Err(EngineError::new(
                        "the prepared cards are no longer matching graveyard cards",
                    ));
                }
                let destination = if cost["position"].as_str() == Some("top") {
                    super::super::card_movement::PrivateZoneDestination::LibraryTop
                } else {
                    super::super::card_movement::PrivateZoneDestination::LibraryBottom
                };
                for id in &selected {
                    self.put_cost_card_in_library(&player_id, id, destination)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
