//! Declarations a card's targeting and permanent keywords expand into.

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
        mut assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        if let Some(bestow_cost) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("bestow"))
            .then(|| rule["ability"]["manaCost"].as_str())
            .flatten()
        }) {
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
                    expanded.push(bestowed);
                }
            }
            assignments = expanded;
        }
        Ok(assignments)
    }
}
