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
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("keywordAbility") && value_kind(&rule["ability"]) == Some("delve")
    })
}

/// One graveyard-exile payment a cast action declares by count.
struct DeferredGraveyardPayment {
    selection_key: String,
    count: usize,
    candidates: Vec<String>,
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
                count,
                candidates: self.delve_payment_candidates(&action.player_id, casting_card_id),
            });
        }
        if action.decisions.get("useEscape").and_then(Value::as_bool) == Some(true)
            && let Some(ability) = escape_ability(card)
            && let Some(decision_id) = ability["costs"][1]["decisionId"].as_str()
            && let Some(count) = declared_payment_count(&action.decisions, decision_id)
        {
            let exile_cost = &ability["costs"][1];
            if keyword_programs::escape_exact_exile_count(exile_cost) != Some(count) {
                return Err(EngineError::new(
                    "the declared escape exile count does not match the escape cost",
                ));
            }
            payments.push(DeferredGraveyardPayment {
                selection_key: decision_id.to_string(),
                count,
                candidates: self.escape_payment_candidates(
                    exile_cost,
                    &action.player_id,
                    casting_card_id,
                ),
            });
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
                    .filter(|cards| cards.len() == payment.count)
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "{} must name exactly its declared {} card(s)",
                            payment.selection_key, payment.count
                        ))
                    })?;
                named
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            } else if payment.count == 0 {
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
        if candidates.len() < payment.count {
            return Err(EngineError::new(format!(
                "{key}: only {} graveyard card(s) can pay for {}",
                candidates.len(),
                payment.count
            )));
        }
        // CR 601.2h: with no alternative there is nothing to choose.
        if candidates.len() == payment.count {
            return Ok(candidates);
        }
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
        let options = Self::resolution_selections(&candidates, payment.count, SELECTION_PREVIEWS)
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
        let request = EngineDecisionRequest {
            id: format!("castingCost:{source_id}:{key}"),
            kind: DecisionKind::ResolutionChoice,
            player_id: action.player_id.clone(),
            source_card: source,
            source_card_instance_id: action.card_instance_id.clone(),
            choice: Some(DecisionChoice::CardSelection {
                decision_id: key.clone(),
                candidate_card_instance_ids: candidates,
                minimum: payment.count,
                maximum: payment.count,
                prompt: format!(
                    "Choose {} card(s) to exile from your graveyard to pay for {source_name}",
                    payment.count
                ),
            }),
            options,
        };
        self.branching_decision_sequence
            .set(self.branching_decision_sequence.get().saturating_add(1));
        self.check_quantity_failure()?;
        let selected = provider.choose_card_instance_ids(&self.state, &request)?;
        validate_decision_card_instance_ids(&request, &selected)?;
        Ok(selected)
    }

    /// The cast `action` with `requested` naming the cards of a graveyard
    /// payment it declares by count, when they are a legal choice for it:
    /// the explicit-cards request shape of canonical casts.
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
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()?;
        (ids.len() == payment.count
            && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
            && ids
                .iter()
                .all(|id| payment.candidates.iter().any(|candidate| candidate == id)))
        .then(|| {
            let mut named = action.clone();
            named
                .decisions
                .insert(selection_key.to_string(), requested.clone());
            named
        })
    }
}
