//! Declarations a card's targeting and permanent keywords expand into.

use super::super::super::keyword_actions;
use super::super::super::*;
use declaration_result::DeclarationReadFailure as Failure;

impl GameEngine {
    /// Expands declarations by awakening each land the controller could target.
    pub(super) fn expand_awaken_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        for _ability in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|rule| {
                awaken_ability_supported(&rule["ability"]).then_some(&rule["ability"])
            })
        {
            let land_targets = self
                .target_candidates(
                    controller_id,
                    &json!({
                        "kind": "permanents",
                        "controller": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" },
                        },
                        "where": { "kind": "cardTypeContains", "value": "Land" },
                    }),
                )
                .unwrap_or_default();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut normal = assignment.clone();
                normal
                    .decisions
                    .insert("awakened".to_string(), Value::Bool(false));
                expanded.push(normal);
                for target in &land_targets {
                    let mut awakened = assignment.clone();
                    awakened
                        .decisions
                        .insert("awakened".to_string(), Value::Bool(true));
                    awakened
                        .targets
                        .insert("awakenLand".to_string(), target.clone());
                    awakened.target_order.push("awakenLand".to_string());
                    expanded.push(awakened);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        assignments
    }

    /// Expands declarations by promising or not promising a gift to each opponent.
    pub(super) fn expand_gift_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        if card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility") && gift_ability_supported(&rule["ability"])
        }) {
            let opponents = self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost && player.id != controller_id)
                .map(|player| player.id.clone())
                .collect::<Vec<_>>();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut without_gift = assignment.clone();
                without_gift
                    .decisions
                    .insert("giftRecipient".to_string(), Value::Null);
                expanded.push(without_gift);
                for opponent_id in &opponents {
                    let mut gifted = assignment.clone();
                    gifted.decisions.insert(
                        "giftRecipient".to_string(),
                        Value::String(opponent_id.clone()),
                    );
                    expanded.push(gifted);
                }
            }
            assignments = expanded;
        }
        assignments
    }

    /// Expands declarations by every object an Aura spell can enchant.
    pub(super) fn expand_enchant_target_declarations<E>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        if let Some(enchant_ability) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("enchant"))
            .then_some(&rule["ability"])
        }) {
            let candidates_shape = enchant_candidates_shape(enchant_ability);
            let candidates = self
                .target_candidates(controller_id, &candidates_shape)
                .ok_or(Failure::GrammarRejected)?;
            let mut expanded = Vec::new();
            for assignment in assignments {
                for target in &candidates {
                    let mut next = assignment.clone();
                    next.targets
                        .insert("enchantTarget".to_string(), target.clone());
                    next.target_order.push("enchantTarget".to_string());
                    expanded.push(next);
                }
            }
            assignments = expanded;
        }
        Ok(assignments)
    }

    /// Expands declarations by casting a bestow card normally or bestowed on each creature.
    pub(super) fn expand_bestow_declarations<E>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        let bestow_ability = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("bestow"))
            .then_some(&rule["ability"])
        });
        if let Some((bestow_cost, bestow_ability)) = bestow_ability
            .and_then(|ability| ability["manaCost"].as_str().map(|cost| (cost, ability)))
        {
            // CR 702.103a, 601.2h: a bestow cost of mana plus a total-mana-
            // value exile (`Bestow—{R}, Collect evidence 6`) declares each
            // minimal graveyard selection; the card being cast is on the
            // stack by then (CR 601.2a) and is never one of them.
            let evidence_selections =
                match keyword_actions::bestow_keyword_exile_cost(bestow_ability) {
                    Some(cost) => {
                        let Some(minimum) = integer_value(&cost["minimum"]) else {
                            return Err(Failure::GrammarRejected);
                        };
                        let cards = self
                            .state
                            .players
                            .iter()
                            .find(|player| player.id == controller_id)
                            .map(|player| {
                                player
                                    .graveyard
                                    .iter()
                                    .filter(|candidate| {
                                        casting_source.is_none_or(|source| {
                                            source.instance_id != candidate.instance_id
                                        }) && cost.get("where").is_none_or(|filter| {
                                            matches_card_filter(&candidate.definition, filter)
                                        })
                                    })
                                    .map(|candidate| {
                                        (
                                            candidate.instance_id.clone(),
                                            mana_value(&candidate.definition),
                                        )
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        Some(keyword_actions::minimal_total_mana_value_selections(
                            &cards,
                            minimum,
                            MAX_DECLARATION_OPTIONS,
                        ))
                    }
                    None => None,
                };
            let candidates = self
                .target_candidates(
                    controller_id,
                    &json!({
                        "kind": "permanents",
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                    }),
                )
                .ok_or(Failure::GrammarRejected)?;
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut creature_cast = assignment.clone();
                creature_cast
                    .decisions
                    .insert("useBestow".to_string(), Value::Bool(false));
                expanded.push(creature_cast);
                for target in &candidates {
                    let mut bestowed = assignment.clone();
                    bestowed
                        .decisions
                        .insert("useBestow".to_string(), Value::Bool(true));
                    bestowed.decisions.insert(
                        "bestowManaCost".to_string(),
                        Value::String(bestow_cost.to_string()),
                    );
                    bestowed
                        .targets
                        .insert("enchantTarget".to_string(), target.clone());
                    bestowed.target_order.push("enchantTarget".to_string());
                    match &evidence_selections {
                        None => expanded.push(bestowed),
                        Some(selections) => {
                            for selection in selections {
                                let mut paid = bestowed.clone();
                                paid.decisions.insert(
                                    keyword_actions::BESTOW_EXILE_DECISION.to_string(),
                                    Value::Array(
                                        selection.iter().cloned().map(Value::String).collect(),
                                    ),
                                );
                                expanded.push(paid);
                                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
            }
            assignments = expanded;
        }
        Ok(assignments)
    }
}
