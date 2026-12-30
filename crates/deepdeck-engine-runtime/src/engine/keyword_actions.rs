//! Keyword actions performed by a resolving keyword ability (event model,
//! docs/oracle-event-model.md).
//!
//! Some keywords name the action their ability performs: a creature with
//! exploit "exploits a creature" when the controller of its exploit ability
//! sacrifices a creature as that ability resolves (CR 702.110b). The keyword
//! row declares that policy (`namedAction` in `keyword-templates-v1.json`);
//! the flattened rule carries it in `keywordProvenance`. When such a rule
//! resolves, each qualifying action recorded during its resolution publishes
//! one record of the named lemma: the subject is the ability source (as it
//! existed, even if it sacrificed itself) and the object is the acted-on
//! permanent. Triggers read it with the generic `eventPattern` shape:
//!
//! ```json
//! {"kind": "eventPattern", "lemma": "exploit",
//!  "subject": {"object": {"kind": "self"}},
//!  "counterpart": {"where": FILTER}}
//! ```
use super::*;

/// The policy of one keyword's named action, read from the rule provenance.
struct NamedActionPolicy<'a> {
    lemma: &'a str,
    /// The engine event that performs the action (`permanentSacrificed`).
    performed_by: &'a str,
}

fn named_action_policy(rule: &Value) -> Option<NamedActionPolicy<'_>> {
    let action = &rule["keywordProvenance"]["namedAction"];
    Some(NamedActionPolicy {
        lemma: action["lemma"].as_str()?,
        performed_by: action["performedBy"].as_str()?,
    })
}

/// True when a rule's keyword names the action its ability performs.
pub(super) fn rule_names_keyword_action(rule: &Value) -> bool {
    named_action_policy(rule).is_some()
}

/// The engine events that can perform a named keyword action.
fn performing_event_kind(performed_by: &str) -> Option<&'static str> {
    match performed_by {
        "sacrifice" => Some("permanentSacrificed"),
        _ => None,
    }
}

/// A trigger event of the named-action family: `Some(supported)`.
pub(super) fn keyword_action_event_supported(event: &Value) -> Option<bool> {
    if value_kind(event) != Some("eventPattern")
        || !matches!(event["lemma"].as_str(), Some("exploit"))
    {
        return None;
    }
    let fields_known = event.as_object().is_some_and(|fields| {
        fields
            .keys()
            .all(|key| ["kind", "lemma", "subject", "counterpart"].contains(&key.as_str()))
    });
    let subject_supported = event["subject"]
        .as_object()
        .is_some_and(|subject| subject.len() == 1)
        && (value_kind(&event["subject"]["object"]) == Some("self")
            || acting_permanents_supported(&event["subject"]["object"]));
    let counterpart_supported = event.get("counterpart").is_none_or(|counterpart| {
        counterpart
            .as_object()
            .is_some_and(|fields| fields.keys().all(|key| key == "where"))
            && counterpart_filter_supported(&counterpart["where"])
    });
    Some(fields_known && subject_supported && counterpart_supported)
}

/// `a creature you control exploits ...`: the acting permanent of another
/// object's keyword action, with an optional controller relation to the
/// observer, a printed-characteristics predicate and the observer excluded.
fn acting_permanents_supported(object: &Value) -> bool {
    value_kind(object) == Some("permanents")
        && object.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| ["kind", "controller", "where", "excludeSource"].contains(&key.as_str()))
        })
        && object
            .get("controller")
            .is_none_or(player_action_events::event_player_reference_supported)
        && object.get("where").is_none_or(card_filter_supported)
        && object.get("excludeSource").is_none_or(Value::is_boolean)
}

/// The acted-on object is read from the performing event's record, which
/// carries whether it was a creature and a token when it was sacrificed.
fn counterpart_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("cardTypeContains") => filter["value"].as_str() == Some("Creature"),
        Some("isToken") => true,
        Some("not") => counterpart_filter_supported(&filter["operand"]),
        Some("and") => filter["operands"]
            .as_array()
            .is_some_and(|operands| operands.iter().all(counterpart_filter_supported)),
        _ => false,
    }
}

fn counterpart_matches(filter: &Value, detail: &Value) -> bool {
    match value_kind(filter) {
        None if filter.is_null() => true,
        Some("cardTypeContains") => detail["wasCreature"].as_bool() == Some(true),
        Some("isToken") => detail["wasToken"].as_bool() == Some(true),
        Some("not") => !counterpart_matches(&filter["operand"], detail),
        Some("and") => filter["operands"].as_array().is_some_and(|operands| {
            operands
                .iter()
                .all(|operand| counterpart_matches(operand, detail))
        }),
        _ => false,
    }
}

impl GameEngine {
    /// Battlefield observers of a keyword action performed by a quantified
    /// permanent (`a creature you control exploits a creature`): the acting
    /// permanent `actor` (as it existed when its ability resolved) satisfies
    /// the subject's controller relation and predicate, and the acted-on
    /// object its counterpart filter. Each triggers with the acted-on
    /// permanent bound. False when a quantity failure stops the publication.
    fn publish_observed_keyword_action(
        &mut self,
        lemma: &str,
        actor: &CardInstance,
        object_id: &str,
        detail: &Value,
    ) -> bool {
        // The acting permanent observes its own action as it last existed
        // when it sacrificed itself (as for its own `this creature exploits`).
        let departed_actor = self
            .permanent_position(&actor.instance_id)
            .is_none()
            .then_some(actor);
        let triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .chain(departed_actor)
            .flat_map(|observer| {
                self.effective_rules(observer)
                    .iter()
                    .filter(|rule| triggered_rule_supported(rule))
                    .filter(|rule| {
                        triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| {
                                let subject = &event["subject"]["object"];
                                value_kind(event) == Some("eventPattern")
                                    && event["lemma"].as_str() == Some(lemma)
                                    && value_kind(subject) == Some("permanents")
                                    && !(subject["excludeSource"].as_bool() == Some(true)
                                        && observer.instance_id == actor.instance_id)
                                    && subject.get("controller").is_none_or(|controller| {
                                        self.event_player_reference_matches(
                                            controller,
                                            observer,
                                            &actor.controller,
                                        )
                                    })
                                    && subject.get("where").is_none_or(|filter| {
                                        matches_card_filter(&actor.definition, filter)
                                    })
                                    && counterpart_matches(&event["counterpart"]["where"], detail)
                            })
                    })
                    .cloned()
                    .map(|rule| (observer.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for (observer, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &observer,
                rule,
                BTreeMap::from([(
                    "triggeringPermanentId".to_string(),
                    Value::String(object_id.to_string()),
                )]),
            );
            if self.check_quantity_failure().is_err() {
                return false;
            }
        }
        true
    }

    /// After `resolved` resolved, publishes its keyword's named action for
    /// each qualifying action its controller performed during resolution
    /// (events recorded from `first_event`).
    pub(super) fn publish_keyword_named_actions(
        &mut self,
        resolved: &StackObject,
        first_event: usize,
    ) {
        let Some(rule) = resolved.ability_rule.as_ref() else {
            return;
        };
        let Some(policy) = named_action_policy(rule) else {
            return;
        };
        // The resolution itself is the action (CR 702.189b): the player
        // performed the named action, observed as its completion signal.
        if policy.performed_by == "resolution" {
            let lemma = policy.lemma.to_string();
            self.publish_ability_signal(
                &resolved.controller,
                &lemma,
                Some(resolved.card.instance_id.clone()),
            );
            return;
        }
        let Some(performing) = performing_event_kind(policy.performed_by) else {
            return;
        };
        let lemma = policy.lemma.to_string();
        let acted_on = self
            .state
            .events
            .iter()
            .skip(first_event)
            .filter(|event| {
                event.kind == performing
                    && event.player_id.as_deref() == Some(resolved.controller.as_str())
            })
            .filter_map(|event| Some((event.card_instance_id.clone()?, event.detail.clone())))
            .collect::<Vec<_>>();
        if acted_on.is_empty() {
            return;
        }
        // The subject's own abilities: the live permanent when it is still
        // the same object, else the object as it was when the ability resolved.
        let source = self
            .permanent_position(&resolved.card.instance_id)
            .map(|(player, index)| self.state.players[player].battlefield[index].clone())
            .filter(|live| {
                Self::tracked_zone_identity(live) == Self::tracked_zone_identity(&resolved.card)
            })
            .unwrap_or_else(|| resolved.card.clone());
        for (object_id, detail) in acted_on {
            let triggers = self
                .effective_rules(&source)
                .iter()
                .filter(|rule| triggered_rule_supported(rule))
                .filter(|rule| {
                    triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| {
                            value_kind(event) == Some("eventPattern")
                                && event["lemma"].as_str() == Some(lemma.as_str())
                                && value_kind(&event["subject"]["object"]) == Some("self")
                                && counterpart_matches(&event["counterpart"]["where"], &detail)
                        })
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in triggers {
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule,
                    BTreeMap::from([(
                        "triggeringPermanentId".to_string(),
                        Value::String(object_id.clone()),
                    )]),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
            if !self.publish_observed_keyword_action(&lemma, &source, &object_id, &detail) {
                return;
            }
            self.record_event(
                "keywordActionPerformed",
                Some(resolved.controller.clone()),
                Some(source.instance_id.clone()),
                json!({ "lemma": lemma, "object": object_id }),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Keyword actions paid as activation costs.
//
// `collect evidence N` (CR 701.59a) is the generic total-mana-value exile
// cost `exileCardsWithTotalManaValue` (any number of the payer's graveyard
// cards, optionally matching `where`, with total mana value N or greater),
// carrying its `namedAction`; `forage` (CR 701.61a) exiles three cards from
// the payer's graveyard or sacrifices a Food. Each is one typed cost whose
// payment is chosen while
// paying (CR 601.2h via 602.2b) and declared in the activation's decisions.
// The cost is never treated as free: an activation whose keyword cost has no
// legal payment offers no action, and a declared payment that no longer
// satisfies the definition is refused when applied.
// ---------------------------------------------------------------------------

/// The decision naming the graveyard cards exiled by a total-mana-value cost.
pub(super) const TOTAL_MANA_VALUE_EXILE_DECISION: &str = "totalManaValueExileCards";
const TOTAL_MANA_VALUE_EXILE_COST: &str = "exileCardsWithTotalManaValue";
/// The decision naming how a forage cost is paid:
/// `{"exile": [three card ids]}` or `{"sacrifice": permanent id}`.
pub(super) const FORAGE_DECISION: &str = "forageCost";
/// CR 701.61a: forage exiles exactly three graveyard cards.
const FORAGE_EXILE_COUNT: usize = 3;

/// The keyword-action costs an activated ability can pay.
pub(super) fn keyword_action_activation_cost_supported(cost: &Value) -> Option<bool> {
    match value_kind(cost) {
        Some(TOTAL_MANA_VALUE_EXILE_COST) => Some(
            integer_value(&cost["minimum"]).is_some_and(|minimum| minimum > 0)
                && cost.get("where").is_none_or(card_filter_supported)
                && cost
                    .get("namedAction")
                    .is_none_or(|action| action.as_str() == Some("collectEvidence"))
                && cost.as_object().is_some_and(|fields| {
                    fields.keys().all(|key| {
                        ["kind", "minimum", "where", "namedAction"].contains(&key.as_str())
                    })
                }),
        ),
        Some("forage") => Some(
            cost.as_object()
                .is_some_and(|fields| fields.keys().all(|key| key == "kind")),
        ),
        _ => None,
    }
}

/// The decision naming the graveyard cards a bestow cost exiles.
pub(super) const BESTOW_EXILE_DECISION: &str = "bestowExileCards";

/// The total-mana-value exile among a bestow ability's additional `costs`
/// (`Bestow—{R}, Collect evidence 6`, CR 702.103a, 701.59a): the only
/// nonmana bestow payment the runtime pays.
pub(super) fn bestow_keyword_exile_cost(ability: &Value) -> Option<&Value> {
    rule_keyword_cost(ability, TOTAL_MANA_VALUE_EXILE_COST)
}

/// The keyword-action costs a bestow ability's `costs` may carry, besides
/// its `manaCost`.
pub(super) fn bestow_additional_costs_supported(ability: &Value) -> bool {
    ability.get("costs").is_none_or(|costs| {
        costs.as_array().is_some_and(|costs| {
            !costs.is_empty()
                && costs.iter().all(|cost| {
                    value_kind(cost) == Some(TOTAL_MANA_VALUE_EXILE_COST)
                        && keyword_action_activation_cost_supported(cost) == Some(true)
                })
        })
    })
}

fn rule_keyword_cost<'a>(rule: &'a Value, kind: &str) -> Option<&'a Value> {
    rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|cost| value_kind(cost) == Some(kind))
}

/// Minimal selections only: a selection with a card whose removal still
/// reaches the minimum is a dominated duplicate of a smaller payment. Every
/// card exiled still counts (CR 701.59a lets the payer exile more), but the
/// offered declarations stay bounded.
pub(super) fn minimal_total_mana_value_selections(
    cards: &[(String, i32)],
    minimum: i32,
    limit: usize,
) -> Vec<Vec<String>> {
    let ids = cards.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
    let value_of = |id: &String| {
        cards
            .iter()
            .find(|(candidate, _)| candidate == id)
            .map_or(0, |(_, value)| *value)
    };
    // A card of mana value 0 never belongs to a minimal selection, and every
    // other card adds at least 1: no minimal selection is larger than N.
    let largest = ids
        .len()
        .min(usize::try_from(minimum.max(0)).unwrap_or(usize::MAX));
    let mut selections = Vec::new();
    for count in 1..=largest {
        for selection in GameEngine::resolution_selections(&ids, count, MAX_DECLARATION_OPTIONS) {
            let total = selection.iter().map(value_of).sum::<i32>();
            let minimal = selection
                .iter()
                .all(|removed| total - value_of(removed) < minimum);
            if total >= minimum && minimal {
                selections.push(selection);
                if selections.len() >= limit {
                    return selections;
                }
            }
        }
    }
    selections
}

/// Every minimal selection, or none when there are too many to look at.
pub(super) fn every_minimal_total_mana_value_selection(
    cards: &[(String, i32)],
    minimum: i32,
) -> Option<Vec<Vec<String>>> {
    // A card of mana value 0 is in none of them.
    let cards = cards
        .iter()
        .filter(|(_, value)| *value > 0)
        .cloned()
        .collect::<Vec<_>>();
    let largest = cards.len().min(usize::try_from(minimum.max(0)).ok()?);
    let mut ways = 1_usize;
    for count in 1..=largest {
        ways = ways * (cards.len() + 1 - count) / count;
        if ways > MAX_DECLARATION_OPTIONS {
            return None;
        }
    }
    let selections =
        minimal_total_mana_value_selections(&cards, minimum, MAX_DECLARATION_OPTIONS + 1);
    (selections.len() <= MAX_DECLARATION_OPTIONS).then_some(selections)
}

impl GameEngine {
    /// The graveyard cards of `player_index` matching `filter` (any card
    /// when absent) with their mana values.
    fn graveyard_mana_values(
        &self,
        player_index: usize,
        filter: Option<&Value>,
    ) -> Vec<(String, i32)> {
        self.state.players[player_index]
            .graveyard
            .iter()
            .filter(|card| {
                filter.is_none_or(|filter| matches_card_filter(&card.definition, filter))
            })
            .map(|card| (card.instance_id.clone(), mana_value(&card.definition)))
            .collect()
    }

    /// The Food permanents the player controls, for a forage sacrifice.
    pub(super) fn controlled_food_ids(&self, player_id: &str) -> Vec<String> {
        let food = json!({ "kind": "subtypeContains", "value": "Food" });
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| permanent.controller == player_id)
            .filter(|permanent| self.permanent_matches_effective_filter(permanent, &food))
            .map(|permanent| permanent.instance_id.clone())
            .collect()
    }

    /// Expands an activation's declarations with every way to pay its
    /// keyword-action costs. False when such a cost has no legal payment.
    pub(super) fn expand_keyword_action_activation_costs(
        &self,
        player_index: usize,
        rule: &Value,
        declarations: &mut Vec<CastingDeclaration>,
    ) -> bool {
        let player_id = self.state.players[player_index].id.clone();
        if let Some(cost) = rule_keyword_cost(rule, TOTAL_MANA_VALUE_EXILE_COST) {
            let Some(minimum) = integer_value(&cost["minimum"]) else {
                return false;
            };
            let selections = minimal_total_mana_value_selections(
                &self.graveyard_mana_values(player_index, cost.get("where")),
                minimum,
                MAX_DECLARATION_OPTIONS,
            );
            *declarations = expand_declarations(declarations, |_| {
                selections
                    .iter()
                    .map(|selection| {
                        (
                            TOTAL_MANA_VALUE_EXILE_DECISION,
                            Value::Array(selection.iter().cloned().map(Value::String).collect()),
                        )
                    })
                    .collect()
            });
            if declarations.is_empty() {
                return false;
            }
        }
        if rule_keyword_cost(rule, "forage").is_some() {
            let graveyard = self.state.players[player_index]
                .graveyard
                .iter()
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>();
            let mut options = Self::resolution_selections(
                &graveyard,
                FORAGE_EXILE_COUNT,
                MAX_DECLARATION_OPTIONS,
            )
            .into_iter()
            .map(|selection| json!({ "exile": selection }))
            .collect::<Vec<_>>();
            options.extend(
                self.controlled_food_ids(&player_id)
                    .into_iter()
                    .map(|food| json!({ "sacrifice": food })),
            );
            *declarations = expand_declarations(declarations, |_| {
                options
                    .iter()
                    .map(|option| (FORAGE_DECISION, option.clone()))
                    .collect()
            });
            if declarations.is_empty() {
                return false;
            }
        }
        true
    }

    /// Pays the total-mana-value exile of a bestowed cast (CR 601.2h) with
    /// its declared graveyard cards, re-checked against the current state.
    /// A cast without `useBestow` or a bestow ability without that cost pays
    /// nothing here.
    pub(super) fn apply_bestow_keyword_costs(
        &mut self,
        player_id: &str,
        card: &CardDefinition,
        source_instance_id: Option<&str>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        if decisions.get("useBestow") != Some(&Value::Bool(true)) {
            return Ok(());
        }
        let Some(cost) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("bestow"))
            .then(|| bestow_keyword_exile_cost(&rule["ability"]))
            .flatten()
            .cloned()
        }) else {
            return Ok(());
        };
        let player_index = self.player_index(player_id)?;
        let minimum = integer_value(&cost["minimum"])
            .ok_or_else(|| EngineError::new("bestow exile cost has no amount"))?;
        let selected =
            declared_card_ids(decisions.get(BESTOW_EXILE_DECISION).unwrap_or(&Value::Null));
        let values = self.graveyard_mana_values(player_index, cost.get("where"));
        let mut total = 0;
        for id in &selected {
            if source_instance_id == Some(id.as_str()) {
                return Err(EngineError::new(
                    "a spell cannot exile itself to pay its cost",
                ));
            }
            total += values
                .iter()
                .find(|(candidate, _)| candidate == id)
                .map(|(_, value)| *value)
                .ok_or_else(|| {
                    EngineError::new("an exiled cost card is no longer a matching graveyard card")
                })?;
        }
        if selected.is_empty() || total < minimum || has_duplicates(&selected) {
            return Err(EngineError::new(
                "the exiled cards do not reach the required total mana value",
            ));
        }
        self.exile_graveyard_cards_as_cost(player_index, &selected)?;
        if cost["namedAction"].as_str() == Some("collectEvidence") {
            self.record_event(
                "evidenceCollected",
                Some(player_id.to_string()),
                source_instance_id.map(ToOwned::to_owned),
                json!({ "amount": minimum, "cards": selected, "totalManaValue": total }),
            );
        }
        Ok(())
    }

    /// Pays the keyword-action costs of an activation with its declared
    /// choices, re-checking each definition against the current state.
    pub(super) fn apply_keyword_action_activation_costs(
        &mut self,
        action: &LegalAction,
        rule: &Value,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&action.player_id)?;
        if let Some(cost) = rule_keyword_cost(rule, TOTAL_MANA_VALUE_EXILE_COST) {
            let minimum = integer_value(&cost["minimum"])
                .ok_or_else(|| EngineError::new("total mana value exile cost has no amount"))?;
            let selected = declared_card_ids(
                action
                    .decisions
                    .get(TOTAL_MANA_VALUE_EXILE_DECISION)
                    .unwrap_or(&Value::Null),
            );
            let values = self.graveyard_mana_values(player_index, cost.get("where"));
            let mut total = 0;
            for id in &selected {
                total += values
                    .iter()
                    .find(|(candidate, _)| candidate == id)
                    .map(|(_, value)| *value)
                    .ok_or_else(|| {
                        EngineError::new(
                            "an exiled cost card is no longer a matching graveyard card",
                        )
                    })?;
            }
            if selected.is_empty() || total < minimum || has_duplicates(&selected) {
                return Err(EngineError::new(
                    "the exiled cards do not reach the required total mana value",
                ));
            }
            self.exile_graveyard_cards_as_cost(player_index, &selected)?;
            // CR 701.59a: the named keyword action was performed.
            if cost["namedAction"].as_str() == Some("collectEvidence") {
                self.record_event(
                    "evidenceCollected",
                    Some(action.player_id.clone()),
                    action.card_instance_id.clone(),
                    json!({ "amount": minimum, "cards": selected, "totalManaValue": total }),
                );
            }
        }
        if rule_keyword_cost(rule, "forage").is_some() {
            let choice = action
                .decisions
                .get(FORAGE_DECISION)
                .cloned()
                .unwrap_or(Value::Null);
            if let Some(food) = choice["sacrifice"].as_str() {
                if !self
                    .controlled_food_ids(&action.player_id)
                    .iter()
                    .any(|id| id == food)
                {
                    return Err(EngineError::new(
                        "forage requires sacrificing a Food you control",
                    ));
                }
                self.move_permanent_to_graveyard_with(
                    food,
                    "sacrificed",
                    replacement_pipeline::reborrow_chooser(&mut provider),
                )?;
            } else {
                let selected = declared_card_ids(&choice["exile"]);
                let graveyard = self.graveyard_mana_values(player_index, None);
                if selected.len() != FORAGE_EXILE_COUNT
                    || has_duplicates(&selected)
                    || !selected
                        .iter()
                        .all(|id| graveyard.iter().any(|(candidate, _)| candidate == id))
                {
                    return Err(EngineError::new(
                        "forage requires exiling three cards from your graveyard",
                    ));
                }
                self.exile_graveyard_cards_as_cost(player_index, &selected)?;
            }
            self.record_event(
                "foraged",
                Some(action.player_id.clone()),
                action.card_instance_id.clone(),
                choice,
            );
        }
        Ok(())
    }

    pub(super) fn exile_graveyard_cards_as_cost(
        &mut self,
        player_index: usize,
        selected: &[String],
    ) -> Result<(), EngineError> {
        for instance_id in selected {
            let Some(card_index) = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == *instance_id)
            else {
                return Err(EngineError::new(
                    "a keyword-action cost card left the graveyard",
                ));
            };
            let card = self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
            self.put_owned_card_into_exile(player_index, card)?;
        }
        Ok(())
    }
}

fn declared_card_ids(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

fn has_duplicates(ids: &[String]) -> bool {
    ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
}

/// Each declaration crossed with each named payment option, bounded.
fn expand_declarations(
    declarations: &[CastingDeclaration],
    options: impl Fn(&CastingDeclaration) -> Vec<(&'static str, Value)>,
) -> Vec<CastingDeclaration> {
    declarations
        .iter()
        .flat_map(|declaration| {
            options(declaration).into_iter().map(move |(id, value)| {
                let mut expanded = declaration.clone();
                expanded.decisions.insert(id.to_string(), value);
                expanded
            })
        })
        .take(MAX_DECLARATION_OPTIONS)
        .collect()
}

#[cfg(test)]
#[path = "keyword_actions_bestow_tests.rs"]
mod bestow_tests;
