use super::super::*;
use crate::oracle::card_structure::static_ability_source_face;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) enum StaticCollectionKeywordParseAttempt {
    Parsed(CanonicalRuleDraft),
    Failed(MachineFailure),
    NotClaimed,
}

/// A parse-once late static adapter. More specific families retain priority;
/// temporal, conditional, and multi-sentence suffixes are never approximated
/// as an unconditional permanent grant.
pub(in crate::oracle::canonical) fn try_parse_promoted_static_collection_keyword_grant(
    input: &AbilityInput<'_>,
) -> StaticCollectionKeywordParseAttempt {
    if !static_ability_source_face(input.face_type_line) {
        return StaticCollectionKeywordParseAttempt::NotClaimed;
    }
    let mut population_cursor = OracleTokenCursor::new("static-card-population", input.tokens);
    match try_recognize_static_card_population(&mut population_cursor) {
        StaticCardPopulationRecognition::Parsed(node) => {
            return match lower_static_card_population(&mut population_cursor, &node) {
                Ok(draft) => StaticCollectionKeywordParseAttempt::Parsed(draft),
                Err(failure) => StaticCollectionKeywordParseAttempt::Failed(failure),
            };
        }
        StaticCardPopulationRecognition::Failed(failure) => {
            return StaticCollectionKeywordParseAttempt::Failed(failure);
        }
        StaticCardPopulationRecognition::NotClaimed => {}
    }
    let mut cursor = OracleTokenCursor::new("static-collection-keyword", input.tokens);
    let grant = match try_recognize_static_collection_keyword_grant(&mut cursor) {
        StaticCollectionKeywordRecognition::Parsed(grant) => grant,
        StaticCollectionKeywordRecognition::NotClaimed
        | StaticCollectionKeywordRecognition::UnsupportedEnvelope(_) => {
            return StaticCollectionKeywordParseAttempt::NotClaimed;
        }
        StaticCollectionKeywordRecognition::Failed(failure) => {
            // The shared static frame reads the same collection subject with
            // every predicate (quoted abilities, base power and toughness,
            // prohibitions): when it owns the whole ability this narrower
            // keyword reader yields to it, and when it committed its own
            // deeper failure (inside a quoted ability) that one is kept.
            match try_parse_static_continuous_effect(input) {
                StaticContinuousParseAttempt::Parsed(_) => {
                    return StaticCollectionKeywordParseAttempt::NotClaimed;
                }
                // At a quotation mark the shared frame's diagnostic wins: it
                // read the quote as a granted ability (`have "Whenever
                // ..."`), which this keyword list cannot. At any other token
                // the keyword list's own item diagnostic is the precise one.
                StaticContinuousParseAttempt::Rejected(deeper)
                    if deeper.token_index > failure.token_index
                        || (deeper.token_index == failure.token_index
                            && input.tokens.get(failure.token_index).is_some_and(|token| {
                                matches!(token.raw.as_str(), "\"" | "\u{201c}" | "\u{201d}")
                            })) =>
                {
                    return StaticCollectionKeywordParseAttempt::Failed(deeper);
                }
                StaticContinuousParseAttempt::Rejected(_)
                | StaticContinuousParseAttempt::NotClaimed => {}
            }
            return StaticCollectionKeywordParseAttempt::Failed(failure);
        }
    };
    let Some(mut objects) = lower_permanent_collection(&grant.objects.predicate) else {
        return StaticCollectionKeywordParseAttempt::Failed(
            cursor.fail("an ownership relation a permanent collection can carry"),
        );
    };
    if let Some(scope) = grant.objects.controller {
        cursor.enter("static.collection-keyword.lower.controller");
        objects["controller"] = match scope {
            ObjectControllerScope::AbilityController => controller(),
            ObjectControllerScope::OpponentOfAbilityController => {
                json!({ "kind": "opponentsOf", "player": controller() })
            }
            ObjectControllerScope::NotAbilityController
            | ObjectControllerScope::EventPlayer
            | ObjectControllerScope::Player(_) => {
                return StaticCollectionKeywordParseAttempt::Failed(cursor.fail(
                    "a static controller scope representable without changing player relations",
                ));
            }
        };
    }
    if grant.exclude_source {
        objects["excludeSource"] = json!(true);
    }
    if grant
        .keywords
        .iter()
        .any(|keyword| matches!(keyword, KeywordAtomNode::ManaCost(_)))
    {
        return StaticCollectionKeywordParseAttempt::Failed(cursor.fail(
            "a granted keyword the engine reads from a static grant (a mana-cost keyword is read from the card itself)",
        ));
    }
    let modifiers = grant
        .keywords
        .into_iter()
        .map(|keyword| match keyword {
            KeywordAtomNode::Parameterless(keyword) => Ok(json!({
                "kind":"grantKeyword","objects":objects.clone(),"keyword":keyword.canonical_name(),
            })),
            KeywordAtomNode::Ward { cost } => Ok(json!({
                "kind":"grantWard","objects":objects.clone(),
                "cost":lower_ward_cost(&cursor, &cost)?,
            })),
            KeywordAtomNode::Protection { qualities } => Ok(json!({
                "kind":"grantProtection","objects":objects.clone(),
                "from":lower_protection_qualities(&qualities),
            })),
            // CR 702.14c: the granted object gains the typed landwalk rule.
            KeywordAtomNode::Landwalk(node) => Ok(json!({
                "kind":"grantKeywordAbility","objects":objects.clone(),
                "ability":{"kind":"keywordAbility","source":self_ref(),"ability":node.ability()},
            })),
            KeywordAtomNode::Quoted(_) => {
                unreachable!("this parent never enables quoted keyword atoms")
            }
            KeywordAtomNode::ManaCost(_) => {
                unreachable!("mana-cost keyword grants are rejected before lowering")
            }
        })
        .collect::<MachineResult<Vec<_>>>();
    let modifiers = match modifiers {
        Ok(modifiers) => modifiers,
        Err(failure) => return StaticCollectionKeywordParseAttempt::Failed(failure),
    };
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    StaticCollectionKeywordParseAttempt::Parsed(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": modifiers,
        }),
        &[
            "Recognize one non-targeting permanent collection through the shared ObjectQuery grammar",
            "Delegate keyword atoms, reminders and list connectors to the shared keyword child",
            "Keep object alternatives separate from independent granted keywords",
            "Lower each keyword to one battlefield-active grantKeyword modifier",
            &trace,
        ],
    ))
}

/// `{"kind":"manaCostOf","card":{"kind":"abilitySource"}}`: within an
/// ability a card has, its own mana cost (CR 202.1). The engine reads it on
/// the card that has the ability, when it has it.
fn mana_cost_of_card() -> Value {
    json!({"kind":"manaCostOf", "card":{"kind":"abilitySource"}})
}

/// The cards of a population as the engine's card query: the zones of the
/// holder population (`cardsInZone`, one per zone, their union for
/// several), or the controller's cards outside the battlefield.
pub(in crate::oracle::canonical) fn lower_card_population(
    cursor: &mut OracleTokenCursor<'_>,
    cards: &CardPopulationNode,
) -> MachineResult<Value> {
    cursor.enter("lower.card-population");
    let filter = lower_card_object_predicate(&cards.predicate);
    let with_filter = |mut query: Value| {
        if !filter.is_null() {
            query["where"] = filter.clone();
        }
        query
    };
    match &cards.location {
        CardPopulationLocationNode::OwnedOutsideBattlefield => Ok(with_filter(
            json!({"kind":"cardsOutsideBattlefield", "owner":controller()}),
        )),
        CardPopulationLocationNode::Zones { holders, zones } => {
            cursor.enter("lower.card-population.holder");
            let holder = match holders {
                ZoneHolderQueryNode::Player(LocalPlayerReference::Controller) => {
                    ("player", controller())
                }
                ZoneHolderQueryNode::Players(players) => {
                    ("players", lower_player_set_reference(*players))
                }
                ZoneHolderQueryNode::Player(_) | ZoneHolderQueryNode::Related(_) => {
                    return Err(cursor.fail(
                        "`your` zone or the zones of a player population, the holders a static ability reads",
                    ));
                }
            };
            cursor.enter("lower.card-population.zones");
            cursor.require(
                zones.iter().all(|zone| {
                    matches!(
                        zone,
                        CardZoneName::Hand
                            | CardZoneName::Graveyard
                            | CardZoneName::Library
                            | CardZoneName::Exile
                    )
                }),
                "a hand, graveyard, library or exile population",
            )?;
            let mut sets = zones
                .iter()
                .map(|zone| {
                    let mut zone_value = json!({"kind":zone.ir_name()});
                    zone_value[holder.0] = holder.1.clone();
                    with_filter(json!({"kind":"cardsInZone", "zone":zone_value}))
                })
                .collect::<Vec<_>>();
            Ok(match sets.len() {
                1 => sets.pop().expect("one zone"),
                _ => json!({"kind":"union", "sets":sets}),
            })
        }
    }
}

/// The ability kinds of keywords whose function the engine reads from the
/// card itself in one zone (CR 113.6): cycling from a hand, flashback,
/// escape and the discard-cast keywords from a graveyard, warp from a hand;
/// flash wherever the card is cast from. An activated ability functions
/// from its own activation zone.
fn granted_rule_functions_in(rule: &Value, zones: Option<&[CardZoneName]>) -> bool {
    let ability_zone = match rule["kind"].as_str() {
        Some("keywordAbility") => match rule["ability"]["kind"].as_str() {
            Some("flash") => return true,
            Some("cycling" | "typecycling" | "basicLandcycling" | "warp") => CardZoneName::Hand,
            Some("flashback" | "escape" | "graveyardCastWithDiscard" | "dredge") => {
                CardZoneName::Graveyard
            }
            _ => return false,
        },
        Some("activatedAbility") => match rule["activationZone"].as_str() {
            Some("hand") => CardZoneName::Hand,
            Some("graveyard") => CardZoneName::Graveyard,
            Some("exile") => CardZoneName::Exile,
            _ => return false,
        },
        _ => return false,
    };
    zones.is_some_and(|zones| zones.iter().all(|zone| *zone == ability_zone))
}

/// The complete rules a granted keyword gives each card of the population.
fn population_keyword_rules(
    cursor: &mut OracleTokenCursor<'_>,
    keyword: &PopulationKeywordNode,
) -> MachineResult<Vec<Value>> {
    cursor.enter("lower.card-population.keyword");
    Ok(match keyword {
        PopulationKeywordNode::Compiled { rules, .. } => rules.clone(),
        PopulationKeywordNode::CardManaCost {
            stated: false,
            keyword,
            ..
        } => {
            return Err(cursor.fail(&format!(
                "a sentence stating the {} cost the population has",
                keyword.word()
            )));
        }
        // CR 702.34a: flashback [cost], the card's own mana cost.
        PopulationKeywordNode::CardManaCost {
            keyword: CardManaCostKeyword::Flashback,
            ..
        } => vec![json!({"kind":"keywordAbility", "source":self_ref(),
            "ability":{"kind":"flashback",
                "cost":{"kind":"payMana", "manaCost":mana_cost_of_card()}}})],
        // CR 702.138a: escape — the card's mana cost and the exile of N
        // other cards from the caster's graveyard.
        PopulationKeywordNode::CardManaCost {
            keyword: CardManaCostKeyword::Escape,
            escape_exile,
            ..
        } => {
            let count = cursor.require_value(
                *escape_exile,
                "the count of other cards escape exiles from the graveyard",
            )?;
            vec![json!({"kind":"keywordAbility", "source":self_ref(),
            "ability":{"kind":"escape", "costs":[
                {"kind":"payMana", "manaCost":mana_cost_of_card()},
                {"kind":"exileGraveyardCards", "player":controller(), "where":Value::Null,
                    "excludeSource":true,
                    "quantity":{"kind":"exactly", "count":integer(count)},
                    "decisionId":"escapeExileCards"},
            ]}})]
        }
    })
}

/// One static ability of a card population: each granted rule becomes a
/// `grantCardRule` the engine gives each card of the population while it is
/// there (CR 113.6); `can't be the targets` becomes `cardsCantBeTargeted`
/// (CR 115.4). `During your turn` is the rule's condition (CR 611.3a).
fn lower_static_card_population(
    cursor: &mut OracleTokenCursor<'_>,
    node: &StaticCardPopulationNode,
) -> MachineResult<CanonicalRuleDraft> {
    let cards = lower_card_population(cursor, &node.cards)?;
    let modifiers = match &node.predicate {
        PopulationStaticPredicateNode::Untargetable(prohibition) => {
            let sources = lower_targeting_prohibition_sources(cursor, prohibition)?;
            let mut modifiers = Vec::new();
            if let Some(permanents) = &node.permanents {
                // `PERMANENTS on the battlefield and CARDS ...`: the same
                // prohibition of the battlefield member, the shared static
                // `cantBeTargeted` over its permanents (CR 115.4).
                cursor.enter("lower.card-population.battlefield-member");
                let objects = lower_static_permanent_query(cursor, permanents)?;
                modifiers.push(json!({
                    "kind":"cantBeTargeted", "objects":objects, "sources":sources.clone(),
                }));
            }
            modifiers.push(json!({"kind":"cardsCantBeTargeted", "cards":cards, "sources":sources}));
            modifiers
        }
        PopulationStaticPredicateNode::Keyword(keyword) => {
            let rules = population_keyword_rules(cursor, keyword)?;
            cursor.enter("lower.card-population.keyword.zone-of-function");
            if let Some(rule) = rules
                .iter()
                .find(|rule| !granted_rule_functions_in(rule, node.cards.zones()))
            {
                return Err(cursor.engine_gap(
                    crate::oracle::canonical::engine_gap::EngineGap::GrantedNonActivatedAbility,
                    &format!(
                        "a granted keyword whose ability the engine reads from the cards' zone (got {})",
                        rule["ability"]["kind"]
                            .as_str()
                            .or_else(|| rule["kind"].as_str())
                            .unwrap_or("an unknown rule")
                    ),
                ));
            }
            rules
                .into_iter()
                .map(|rule| json!({"kind":"grantCardRule", "cards":cards.clone(), "ability":rule}))
                .collect()
        }
    };
    let mut rule = json!({
        "kind": "staticAbility",
        "source": self_ref(),
        "activeWhile": active_while_battlefield(),
        "modifiers": modifiers,
    });
    if node.during_controller_turn {
        // `during your turn` is the proposition `it's your turn` (CR 500.1).
        rule["condition"] = lower_condition(&BooleanConditionNode::Atom(
            ConditionAtom::TurnOwnership(ControllerTurnPropositionNode {
                is_controller_turn: true,
            }),
        ));
    }
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Ok(draft(
        rule,
        &[
            "Recognize one card population through the shared object set and zone-holder children",
            "Compile the population's keyword through the ordinary keyword pipeline, or state its cost by amendment",
            "Lower each granted rule to one battlefield-active grantCardRule over the population",
            trace.as_str(),
        ],
    ))
}

#[cfg(test)]
#[path = "static_collection_keyword_tests.rs"]
mod tests;
