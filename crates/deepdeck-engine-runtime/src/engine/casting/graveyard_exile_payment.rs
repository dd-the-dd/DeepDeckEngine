//! Graveyard-exile payments a cast declares by count and pays with the
//! cards its caster chooses while paying (CR 601.2g-h).
//!
//! Delve (CR 702.66a-b) and an escape cost exiling an exact number of other
//! cards (CR 702.138a) exile cards from their caster's graveyard while the
//! spell's total cost, already locked (CR 601.2f), is paid. Whether a count
//! is payable depends only on how many graveyard cards satisfy the cost's
//! predicate, so a cast action declares `<selection>Count`. The exact cards
//! stay a player decision named `<selection>`: the decision provider is asked
//! for them when the cost is paid, and the spell records exactly those cards
//! for the rules that read them (`exiled with it`). An action that already
//! names its cards is checked against its declared count instead.

use super::super::*;

/// The decision naming the cards a delve payment exiles.
pub(in crate::engine) const DELVE_CARDS: &str = "delveCards";

/// Most card-selection previews offered to index-based providers; a direct
/// card response may name any legal selection of the candidates.
const SELECTION_PREVIEWS: usize = 128;

/// The decision declaring how many cards the selection `selection_key` exiles.
pub(in crate::engine) fn payment_count_key(selection_key: &str) -> String {
    format!("{selection_key}Count")
}

/// The number of cards a cast action declares for `selection_key`.
pub(in crate::engine) fn declared_payment_count(
    decisions: &BTreeMap<String, Value>,
    selection_key: &str,
) -> Option<usize> {
    decisions
        .get(&payment_count_key(selection_key))
        .and_then(Value::as_u64)
        .and_then(|count| usize::try_from(count).ok())
}

/// The cards a delve payment exiles: its named cards, else its declared count.
pub(in crate::engine) fn declared_delve_payment(decisions: &BTreeMap<String, Value>) -> usize {
    decisions
        .get(DELVE_CARDS)
        .and_then(Value::as_array)
        .map(Vec::len)
        .or_else(|| declared_payment_count(decisions, DELVE_CARDS))
        .unwrap_or(0)
}

pub(in crate::engine) fn has_delve(card: &CardDefinition) -> bool {
    printed_keyword_abilities(card).any(|ability| value_kind(ability) == Some("delve"))
}

/// The decision declaring that the selection selection_key, whose size an
/// aggregate condition bounds instead of a count, is chosen while paying.
pub(in crate::engine) fn payment_deferred_key(selection_key: &str) -> String {
    format!("{selection_key}Deferred")
}

/// One graveyard-exile payment a cast action declares by count, or by an
/// aggregate condition over the chosen set.
struct DeferredGraveyardPayment {
    selection_key: String,
    minimum: usize,
    maximum: usize,
    candidates: Vec<String>,
    /// The escape exile cost whose aggregate condition a selection meets.
    aggregate: Option<Value>,
}

impl GameEngine {
    /// The caster's graveyard cards, other than the spell being cast, that
    /// can pay delve (CR 702.66a).
    pub(in crate::engine) fn delve_payment_candidates(
        &self,
        controller_id: &str,
        casting_card_id: Option<&str>,
    ) -> Vec<String> {
        self.graveyard_payment_candidates(controller_id, casting_card_id, None)
    }

    /// The caster's other graveyard cards that satisfy an escape exile's
    /// predicate (CR 702.138a).
    pub(in crate::engine) fn escape_payment_candidates(
        &self,
        exile_cost: &Value,
        controller_id: &str,
        casting_card_id: Option<&str>,
    ) -> Vec<String> {
        self.graveyard_payment_candidates(
            controller_id,
            casting_card_id,
            Some(&exile_cost["where"]),
        )
    }

    fn graveyard_payment_candidates(
        &self,
        controller_id: &str,
        casting_card_id: Option<&str>,
        predicate: Option<&Value>,
    ) -> Vec<String> {
        let Ok(player_index) = self.player_index(controller_id) else {
            return Vec::new();
        };
        self.state.players[player_index]
            .graveyard
            .iter()
            .filter(|card| Some(card.instance_id.as_str()) != casting_card_id)
            .filter(|card| {
                predicate.is_none_or(|filter| matches_card_filter(&card.definition, filter))
            })
            .map(|card| card.instance_id.clone())
            .collect()
    }

    /// The graveyard-exile payments `action` declares by count for `card`.
    fn deferred_graveyard_payments(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<Vec<DeferredGraveyardPayment>, EngineError> {
        let casting_card_id = action.card_instance_id.as_deref();
        let mut payments = Vec::new();
        if let Some(count) = declared_payment_count(&action.decisions, DELVE_CARDS) {
            if !has_delve(card) {
                return Err(EngineError::new(
                    "a delve count was declared for a spell without delve",
                ));
            }
            payments.push(DeferredGraveyardPayment {
                selection_key: DELVE_CARDS.to_string(),
                minimum: count,
                maximum: count,
                candidates: self.delve_payment_candidates(&action.player_id, casting_card_id),
                aggregate: None,
            });
        }
        if action.decisions.get("useEscape").and_then(Value::as_bool) == Some(true)
            && let Some(ability) = escape_ability(card)
            && let Some(decision_id) = ability["costs"][1]["decisionId"].as_str()
        {
            let exile_cost = &ability["costs"][1];
            let candidates =
                self.escape_payment_candidates(exile_cost, &action.player_id, casting_card_id);
            if let Some(count) = declared_payment_count(&action.decisions, decision_id) {
                if keyword_programs::escape_exact_exile_count(exile_cost) != Some(count) {
                    return Err(EngineError::new(
                        "the declared escape exile count does not match the escape cost",
                    ));
                }
                payments.push(DeferredGraveyardPayment {
                    selection_key: decision_id.to_string(),
                    minimum: count,
                    maximum: count,
                    candidates,
                    aggregate: None,
                });
            } else if action
                .decisions
                .get(&payment_deferred_key(decision_id))
                .and_then(Value::as_bool)
                == Some(true)
            {
                if keyword_programs::escape_exact_exile_count(exile_cost).is_some() {
                    return Err(EngineError::new(
                        "an exact escape exile is declared by count, not deferred",
                    ));
                }
                let sizes = keyword_programs::escape_selection_sizes(exile_cost, candidates.len());
                payments.push(DeferredGraveyardPayment {
                    selection_key: decision_id.to_string(),
                    minimum: *sizes.start(),
                    maximum: *sizes.end(),
                    candidates,
                    aggregate: Some(exile_cost.clone()),
                });
            }
        }
        Ok(payments)
    }

    /// Chooses the exact cards of every graveyard-exile payment `action`
    /// declares by count (CR 601.2h). Returns the action with each selection
    /// named, or `None` when it declares no such payment.
    pub(in crate::engine) fn choose_deferred_graveyard_payments(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<LegalAction>, EngineError> {
        let payments = self.deferred_graveyard_payments(action, card)?;
        if payments.is_empty() {
            return Ok(None);
        }
        let mut resolved = action.clone();
        // A graveyard card pays at most one of the spell's costs.
        let mut used = BTreeSet::new();
        for payment in payments {
            let selected = if let Some(named) = action.decisions.get(&payment.selection_key) {
                let named = named
                    .as_array()
                    .map(|cards| {
                        cards
                            .iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .filter(|cards| self.payment_selection_is_legal(action, &payment, cards))
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "{} must name {}..={} legal card(s) for its payment",
                            payment.selection_key, payment.minimum, payment.maximum
                        ))
                    })?;
                named
            } else if payment.maximum == 0 {
                continue;
            } else {
                let selected =
                    self.choose_graveyard_payment_cards(&resolved, &payment, &used, provider)?;
                resolved.decisions.insert(
                    payment.selection_key.clone(),
                    Value::Array(selected.iter().cloned().map(Value::String).collect()),
                );
                selected
            };
            for instance_id in selected {
                if !used.insert(instance_id) {
                    return Err(EngineError::new(
                        "the same graveyard card cannot pay two casting costs",
                    ));
                }
            }
        }
        Ok(Some(resolved))
    }

    /// Whether `selected` pays `payment`: distinct candidates, within its
    /// bounds, meeting its aggregate condition (CR 702.138a).
    fn payment_selection_is_legal(
        &self,
        action: &LegalAction,
        payment: &DeferredGraveyardPayment,
        selected: &[String],
    ) -> bool {
        (payment.minimum..=payment.maximum).contains(&selected.len())
            && selected.iter().collect::<BTreeSet<_>>().len() == selected.len()
            && selected
                .iter()
                .all(|id| payment.candidates.iter().any(|candidate| candidate == id))
            && self.payment_aggregate_is_met(action, payment, selected)
    }

    fn payment_aggregate_is_met(
        &self,
        action: &LegalAction,
        payment: &DeferredGraveyardPayment,
        selected: &[String],
    ) -> bool {
        let Some(exile_cost) = &payment.aggregate else {
            return true;
        };
        let Ok(player_index) = self.player_index(&action.player_id) else {
            return false;
        };
        let graveyard = &self.state.players[player_index].graveyard;
        keyword_programs::escape_selection_satisfies(
            exile_cost,
            selected.iter().filter_map(|instance_id| {
                graveyard
                    .iter()
                    .find(|card| card.instance_id == *instance_id)
                    .map(|card| &*card.definition)
            }),
        )
    }

    fn choose_graveyard_payment_cards(
        &mut self,
        action: &LegalAction,
        payment: &DeferredGraveyardPayment,
        used: &BTreeSet<String>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Vec<String>, EngineError> {
        let key = &payment.selection_key;
        let candidates = payment
            .candidates
            .iter()
            .filter(|instance_id| !used.contains(*instance_id))
            .cloned()
            .collect::<Vec<_>>();
        if candidates.len() < payment.minimum
            || !self.payment_aggregate_is_met(action, payment, &candidates)
        {
            return Err(EngineError::new(format!(
                "{key}: the {} remaining graveyard card(s) cannot pay for it",
                candidates.len()
            )));
        }
        // CR 601.2h: with no alternative there is nothing to choose.
        if candidates.len() == payment.minimum {
            return Ok(candidates);
        }
        let maximum = payment.maximum.min(candidates.len());
        let source = action
            .card_instance_id
            .as_deref()
            .and_then(|instance_id| self.card_outside_battlefield(instance_id))
            .cloned();
        let source_id = action.card_instance_id.clone().unwrap_or_default();
        let source_name = source.as_ref().map_or_else(
            || "the spell".to_string(),
            |card| card.definition.name.clone(),
        );
        let stated_constraints = payment
            .aggregate
            .as_ref()
            .and_then(keyword_programs::escape_distinct_card_types)
            .map(|value| SelectionConstraint::DistinctValueCountAtLeast {
                property: "cardType".to_string(),
                value,
                values: self.stated_card_values(&candidates, |card| {
                    distinct_card_types([card])
                        .into_iter()
                        .map(str::to_string)
                        .collect()
                }),
            })
            .into_iter()
            .collect::<Vec<_>>();
        // Previews: legal selections, smallest first.
        let mut previews = Vec::new();
        for size in payment.minimum..=maximum {
            previews.extend(
                Self::legal_selections(
                    &candidates,
                    size,
                    SELECTION_PREVIEWS - previews.len(),
                    &stated_constraints,
                )
                .into_iter()
                .filter(|selection| self.payment_aggregate_is_met(action, payment, selection)),
            );
            if previews.len() >= SELECTION_PREVIEWS {
                break;
            }
        }
        let options = previews
            .into_iter()
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("castingCost:{source_id}:{key}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: action.player_id.clone(),
                label: format!(
                    "Exile {}",
                    selection
                        .iter()
                        .map(|instance_id| self.card_name_for_instance(instance_id))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                card_instance_id: action.card_instance_id.clone(),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    key.clone(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let prompt = if payment.minimum == maximum {
            format!(
                "Choose {} card(s) to exile from your graveyard to pay for {source_name}",
                payment.minimum
            )
        } else {
            format!(
                "Choose {}..={maximum} card(s) to exile from your graveyard to pay for {source_name}",
                payment.minimum
            )
        };
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!("castingCost:{source_id}:{key}"),
            kind: DecisionKind::ResolutionChoice,
            player_id: action.player_id.clone(),
            source_card: source,
            source_card_instance_id: action.card_instance_id.clone(),
            choice: Some(DecisionChoice::CardSelection {
                decision_id: key.clone(),
                candidate_card_instance_ids: candidates,
                minimum: payment.minimum,
                maximum,
                prompt,
                set_constraints: stated_constraints,
            }),
            options,
        };
        self.branching_decision_sequence
            .set(self.branching_decision_sequence.get().saturating_add(1));
        self.check_quantity_failure()?;
        let selected = provider
            .choose_card_instance_ids(&self.state, &self.state.addressed_request(&request))?;
        validate_decision_card_instance_ids(&request, &selected)?;
        if !self.payment_aggregate_is_met(action, payment, &selected) {
            return Err(EngineError::new(format!(
                "{key}: the chosen cards do not meet the cost's condition"
            )));
        }
        Ok(selected)
    }

    /// The cast `action` with `requested` naming the cards of a graveyard
    /// payment it declares by count or defers, when they are a legal choice
    /// for it: the explicit-cards request shape of canonical casts.
    pub(in crate::engine) fn name_deferred_graveyard_payment(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
        selection_key: &str,
        requested: &Value,
    ) -> Option<LegalAction> {
        let payment = self
            .deferred_graveyard_payments(action, card)
            .ok()?
            .into_iter()
            .find(|payment| payment.selection_key == selection_key)?;
        let ids = requested
            .as_array()?
            .iter()
            .map(|id| id.as_str().map(ToOwned::to_owned))
            .collect::<Option<Vec<_>>>()?;
        self.payment_selection_is_legal(action, &payment, &ids)
            .then(|| {
                let mut named = action.clone();
                named
                    .decisions
                    .insert(selection_key.to_string(), requested.clone());
                named
            })
    }
}
