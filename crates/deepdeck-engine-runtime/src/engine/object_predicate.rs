//! Definition-only object-predicate evaluation.
//!
//! Shared definition predicates keep changeling restricted to the versioned
//! creature-subtype domain. Runtime state such as controller, zone, or
//! effective characteristics does not belong in this immutable view. The one
//! piece of object state it reads is the rule-metadata gate (level/station
//! bands, Class levels, Room doors): a permanent's printed abilities inside a
//! closed band are not its abilities (CR 711.2a, 722.2a), and an object off
//! the battlefield reads every gate at rest.

use crate::engine::PrintedRules;
use serde_json::Value;

use super::mana::{color_name_to_symbol, parse_mana_symbols};
use super::{
    CardDefinition, CardInstance, GameEngine, SharedCardDefinition, StackObject,
    card_color_symbols, has_card_subtype, has_card_type, integer_value, keyword_rule_supported,
    mana_value, rule_contains_keyword, rule_contains_kind, type_line_contains, value_kind,
};

#[derive(Clone, Copy, Debug)]
pub(in crate::engine) struct DefinitionView<'a> {
    definition: &'a CardDefinition,
    /// The permanent whose printed rules are read; `None` off the battlefield.
    permanent: Option<&'a CardInstance>,
}

impl<'a> DefinitionView<'a> {
    pub(in crate::engine) fn new(definition: &'a CardDefinition) -> Self {
        Self {
            definition,
            permanent: None,
        }
    }

    /// The printed layer of a battlefield permanent, behind its band gates.
    pub(in crate::engine) fn for_permanent(permanent: &'a CardInstance) -> Self {
        Self {
            definition: &permanent.definition,
            permanent: Some(permanent),
        }
    }

    pub(super) fn definition(self) -> &'a CardDefinition {
        self.definition
    }

    /// Whether a printed rule's metadata gate is open for this object.
    pub(super) fn rule_gate_open(self, rule: &Value) -> bool {
        match self.permanent {
            Some(permanent) => GameEngine::rule_metadata_active_for_source(permanent, rule),
            None => GameEngine::rule_metadata_active_off_battlefield(rule),
        }
    }

    /// Supported printed keyword rules whose gate is open.
    pub(super) fn keyword_rules(self) -> impl Iterator<Item = &'a Value> {
        self.definition
            .printed_rules()
            .iter()
            .filter(move |rule| keyword_rule_supported(rule) && self.rule_gate_open(rule))
    }

    pub(super) fn has_keyword(self, keyword: &str) -> bool {
        self.keyword_rules()
            .any(|rule| rule_contains_keyword(rule, keyword))
    }
}

impl<'a> From<&'a CardDefinition> for DefinitionView<'a> {
    fn from(definition: &'a CardDefinition) -> Self {
        Self::new(definition)
    }
}

impl<'a> From<&'a SharedCardDefinition> for DefinitionView<'a> {
    fn from(definition: &'a SharedCardDefinition) -> Self {
        Self::new(definition)
    }
}

pub(super) fn compare_integers(left: i32, operator: Option<&str>, right: i32) -> bool {
    match operator {
        Some(">=") => left >= right,
        Some(">") => left > right,
        Some("<=") => left <= right,
        Some("<") => left < right,
        Some("==") => left == right,
        _ => false,
    }
}

/// Changeling grants creature subtypes only. Membership comes from the same
/// versioned canonical registry as Oracle, without depending on its compiler.
pub(super) fn is_creature_subtype(value: &str) -> bool {
    static TYPES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let types = TYPES.get_or_init(|| {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Registry {
            schema_version: String,
            canonical: Vec<String>,
        }
        let registry: Registry = serde_json::from_str(include_str!(
            "../../../../data/oracle-vocabulary/creature-subtypes-cr-205.3m-2026-11-06.json"
        ))
        .expect("embedded creature-subtype registry must deserialize");
        assert_eq!(registry.schema_version, "deepdeck-creature-subtypes/v1");
        let mut names: Vec<_> = registry
            .canonical
            .into_iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        assert!(
            !names.is_empty(),
            "creature-subtype registry must be nonempty"
        );
        names.sort_unstable();
        assert!(
            names.windows(2).all(|pair| pair[0] != pair[1]),
            "duplicate creature subtype"
        );
        names
    });
    // Compare folded bytes without allocating a new normalized String per query.
    types
        .binary_search_by(|candidate| {
            candidate
                .bytes()
                .cmp(value.bytes().map(|b| b.to_ascii_lowercase()))
        })
        .is_ok()
}

fn is_permanent_card(card: &CardDefinition) -> bool {
    [
        "Artifact",
        "Battle",
        "Creature",
        "Enchantment",
        "Land",
        "Planeswalker",
    ]
    .into_iter()
    .any(|card_type| has_card_type(card, card_type))
}

/// Evaluates the existing definition-level predicate schema against an
/// immutable card definition. Creature-subtype membership is shared with
/// effective permanent predicates; other subtype families remain explicit.
pub(in crate::engine) fn matches_object_predicate(
    view: DefinitionView<'_>,
    predicate: &Value,
) -> bool {
    match try_evaluate_predicate(predicate, &mut |leaf| {
        Ok::<_, std::convert::Infallible>(matches_object_atom(view, leaf))
    }) {
        Ok(value) => value,
        Err(never) => match never {},
    }
}

/// The filter of a card-types measure over graveyard cards: absent, or a
/// predicate every leaf of which the definition view evaluates.
pub(super) fn distinct_card_type_filter_supported(filter: &Value) -> bool {
    filter.is_null()
        || try_map_predicate_leaves(filter, 0, &mut |leaf| {
            if definition_atom_supported(leaf) {
                Ok(leaf.clone())
            } else {
                Err(super::EngineError::new(
                    "unsupported card-types measure filter",
                ))
            }
        })
        .is_ok()
}

/// Property applicability of this definition view, independent of a caller's
/// broad IR schema. State-only predicates cannot become false under NOT.
pub(super) fn definition_atom_supported(predicate: &Value) -> bool {
    match super::value_kind(predicate) {
        Some(
            "cardTypeContains"
            | "subtypeContains"
            | "typeLineContains"
            | "nameEquals"
            | "nameStartsWith"
            | "isToken"
            | "isCommander"
            | "isLegendary"
            | "isBasic"
            | "isPermanentCard"
            | super::object_predicate_eval::IS_DOUBLE_FACED
            | HAS_ADVENTURE
            | HAS_ABILITY
            | HAS_MANA_ABILITY
            | HAS_ACTIVATED_ABILITY
            | "hasKeyword"
            | "manaCostContainsX"
            | "manaCostEquals"
            | "historic"
            | "colorDoesNotContain"
            | "colorContains",
        ) => super::card_filter_supported(predicate),
        Some("compare") => {
            matches!(
                super::value_kind(&predicate["left"]),
                Some("manaValueOf" | "colorCountOf")
            ) && super::card_filter_supported(predicate)
        }
        // Only a printed parity: a chosen one is a decision this view lacks.
        Some(MANA_VALUE_PARITY) => literal_parity(predicate).is_some(),
        _ => false,
    }
}

/// `with an even|odd mana value` (CR 202.3): the parity of the candidate's
/// mana value. A literal parity is the string `even` or `odd`; a parity
/// chosen as the ability resolves is a `decisionResult` read by the
/// decision-aware matcher (`filters/cards.rs`).
pub(in crate::engine) const MANA_VALUE_PARITY: &str = "manaValueParity";

/// `Some(true)` for a literal even parity, `Some(false)` for odd.
pub(in crate::engine) fn literal_parity(predicate: &Value) -> Option<bool> {
    match predicate["parity"].as_str() {
        Some("even") => Some(true),
        Some("odd") => Some(false),
        _ => None,
    }
}

/// `that has an Adventure` (CR 715.1): the card is printed with an Adventure
/// spell part, which the playable-card adapter links as its `adventureSpell`
/// rule (`adventure.rs`). A printed fact of the card in every zone.
pub(in crate::engine) const HAS_ADVENTURE: &str = "hasAdventure";

/// Whether `card` is an adventurer card (CR 715.1).
pub(in crate::engine) fn definition_has_adventure(card: &CardDefinition) -> bool {
    card.printed_rules()
        .iter()
        .any(|rule| value_kind(rule) == Some("adventureSpell"))
}

/// `with abilities` / `with no abilities` (negated): the object has at
/// least one ability (CR 113.1).
pub(in crate::engine) const HAS_ABILITY: &str = "hasAbility";
/// `with a mana ability` (CR 605.1).
pub(in crate::engine) const HAS_MANA_ABILITY: &str = "hasManaAbility";
/// `with an activated ability that isn't a mana ability` (CR 602.1,
/// 605.1a): the compiled `activatedAbility` kind is never a mana ability,
/// which compiles as `manaAbility`.
pub(in crate::engine) const HAS_ACTIVATED_ABILITY: &str = "hasActivatedAbility";

/// The basic land types, each of which grants its land an intrinsic mana
/// ability that is not printed as a rule (CR 305.6).
const BASIC_LAND_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// Whether a compiled rule is an ability of its object (CR 113.1). A
/// spell's instructions are its spell ability (CR 113.3a) and a
/// replacement effect is printed as a static ability (CR 614.1); markers,
/// dungeon rooms and the alternative spell of an adventure or prepare card
/// are not abilities of the object as it is (CR 715.3).
fn rule_is_ability(rule: &Value) -> bool {
    matches!(
        value_kind(rule),
        Some(
            "spellAbility"
                | "activatedAbility"
                | "manaAbility"
                | "triggeredAbility"
                | "staticAbility"
                | "replacementEffect"
                | "keywordAbility"
                | "keywordAbilityGroup"
        )
    )
}

/// A triggered mana ability (CR 605.1b): it triggers from a mana ability
/// and adds mana.
fn rule_is_triggered_mana_ability(rule: &Value) -> bool {
    value_kind(rule) == Some("triggeredAbility")
        && matches!(
            value_kind(&rule["event"]),
            Some(
                "attachedPermanentManaAbilityActivated" | "controlledPermanentManaAbilityActivated"
            )
        )
        && rule_contains_kind(&rule["effects"], "addMana")
}

/// Whether `rules` (the object's abilities as its caller reads them) hold an
/// ability of the class an ability-presence atom names. `intrinsic` is
/// whether the object still has the intrinsic mana ability of its basic land
/// types (it does unless it lost all abilities).
pub(in crate::engine) fn rules_have_ability_class<'a>(
    kind: &str,
    card: &CardDefinition,
    mut rules: impl Iterator<Item = &'a Value>,
    intrinsic: bool,
) -> bool {
    let intrinsic_mana = intrinsic
        && BASIC_LAND_TYPES
            .iter()
            .any(|land_type| has_card_subtype(card, land_type));
    match kind {
        HAS_ABILITY => intrinsic_mana || rules.any(rule_is_ability),
        HAS_MANA_ABILITY => {
            intrinsic_mana
                || rules.any(|rule| {
                    value_kind(rule) == Some("manaAbility") || rule_is_triggered_mana_ability(rule)
                })
        }
        HAS_ACTIVATED_ABILITY => rules.any(|rule| value_kind(rule) == Some("activatedAbility")),
        _ => false,
    }
}

impl GameEngine {
    /// An ability-presence atom over the abilities a permanent has now:
    /// printed abilities that function, then granted ones; ability loss
    /// removes them, the intrinsic mana ability of a basic land type
    /// included (CR 613.1f).
    pub(in crate::engine) fn permanent_has_ability_class(
        &self,
        permanent: &CardInstance,
        kind: &str,
    ) -> bool {
        let rules = self.effective_rules(permanent);
        rules_have_ability_class(
            kind,
            &permanent.definition,
            rules.iter(),
            !self.permanent_loses_all_abilities(permanent),
        )
    }
}

/// Whether the card's own text gives it the subtype ("This land is every
/// nonbasic land type"): a characteristic-defining ability, which works in
/// every zone (CR 604.3). On the battlefield the type layer reads it, as an
/// effect may have set the subtypes there (CR 305.7).
fn defines_own_subtype(card: &CardDefinition, subtype: &str) -> bool {
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("staticAbility")
            && value_kind(&rule["source"]) == Some("self")
            && value_kind(&rule["activeWhile"]) == Some("inZone")
            && value_kind(&rule["activeWhile"]["object"]) == Some("self")
            && rule["condition"].is_null()
            && rule["modifiers"].as_array().is_some_and(|modifiers| {
                modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("addSubtype")
                        && value_kind(&modifier["objects"]) == Some("self")
                        && modifier["subtype"]
                            .as_str()
                            .is_some_and(|value| value.eq_ignore_ascii_case(subtype))
                })
            })
    })
}

pub(super) fn matches_object_atom(view: DefinitionView<'_>, predicate: &Value) -> bool {
    let card = view.definition();
    match value_kind(predicate) {
        Some("cardTypeContains") => predicate["value"]
            .as_str()
            .is_some_and(|value| has_card_type(card, value)),
        Some("subtypeContains") => predicate["value"].as_str().is_some_and(|value| {
            (is_creature_subtype(value) && view.has_keyword("changeling"))
                || has_card_subtype(card, value)
                || (view.permanent.is_none() && defines_own_subtype(card, value))
        }),
        Some("typeLineContains") => predicate["value"].as_str().is_some_and(|value| {
            card.type_line
                .to_ascii_lowercase()
                .contains(&value.to_ascii_lowercase())
        }),
        Some("nameEquals") => predicate["value"]
            .as_str()
            .is_some_and(|value| card.name.eq_ignore_ascii_case(value)),
        Some("nameStartsWith") => predicate["value"].as_str().is_some_and(|value| {
            card.name
                .to_ascii_lowercase()
                .starts_with(&value.to_ascii_lowercase())
        }),
        Some("isToken") => card.is_token,
        Some("isCommander") => card.is_commander,
        Some("isLegendary") => card.type_line.starts_with("Legendary "),
        Some("isBasic") => card
            .type_line
            .split_whitespace()
            .any(|word| word.eq_ignore_ascii_case("Basic")),
        Some("isPermanentCard") => is_permanent_card(card),
        Some(super::object_predicate_eval::IS_DOUBLE_FACED) => {
            super::object_predicate_eval::definition_is_double_faced(card)
        }
        Some(HAS_ADVENTURE) => definition_has_adventure(card),
        Some("totalPowerAndToughnessAtMost") => {
            let maximum = integer_value(&predicate["value"]).unwrap_or(i32::MAX);
            let power = printed_stat(card.power.as_deref());
            let toughness = printed_stat(card.toughness.as_deref());
            power.saturating_add(toughness) <= maximum
        }
        Some(kind @ (HAS_ABILITY | HAS_MANA_ABILITY | HAS_ACTIVATED_ABILITY)) => {
            rules_have_ability_class(
                kind,
                card,
                card.printed_rules()
                    .iter()
                    .filter(|rule| view.rule_gate_open(rule)),
                true,
            )
        }
        Some(MANA_VALUE_PARITY) => {
            literal_parity(predicate).is_some_and(|even| (mana_value(card) % 2 == 0) == even)
        }
        Some("hasKeyword") => predicate["value"]
            .as_str()
            .is_some_and(|keyword| view.has_keyword(keyword)),
        Some("manaCostContainsX") => parse_mana_symbols(&card.mana_cost)
            .iter()
            .any(|symbol| symbol == "X"),
        Some("manaCostEquals") => predicate["value"]
            .as_str()
            .is_some_and(|value| card.mana_cost.eq_ignore_ascii_case(value)),
        Some("historic") => {
            has_card_type(card, "Artifact")
                || card.type_line.starts_with("Legendary ")
                || type_line_contains(&card.type_line, "Saga")
        }
        Some("colorDoesNotContain") => predicate["value"].as_str().is_some_and(|color| {
            let Some(symbol) = color_name_to_symbol(color) else {
                return false;
            };
            view.has_keyword("devoid") || !card_color_symbols(card).contains(symbol)
        }),
        Some("colorContains") => predicate["value"].as_str().is_some_and(|color| {
            color_name_to_symbol(color)
                .is_some_and(|symbol| card_color_symbols(card).contains(symbol))
        }),
        Some("compare")
            if value_kind(&predicate["left"]) == Some("manaValueOf")
                && value_kind(&predicate["left"]["object"]) == Some("candidate") =>
        {
            let Some(right) =
                integer_value(&predicate["right"]).and_then(|value| i32::try_from(value).ok())
            else {
                return false;
            };
            compare_integers(mana_value(card), predicate["operator"].as_str(), right)
        }
        Some("compare")
            if value_kind(&predicate["left"]) == Some("colorCountOf")
                && value_kind(&predicate["left"]["object"]) == Some("candidate") =>
        {
            let Some(right) =
                integer_value(&predicate["right"]).and_then(|value| i32::try_from(value).ok())
            else {
                return false;
            };
            compare_integers(
                card_color_symbols(card).len() as i32,
                predicate["operator"].as_str(),
                right,
            )
        }
        Some("compare")
            if value_kind(&predicate["left"]) == Some("powerOf")
                && value_kind(&predicate["left"]["object"]) == Some("candidate") =>
        {
            let left = printed_stat(card.power.as_deref());
            let Some(right) = integer_value(&predicate["right"])
                .and_then(|value| i32::try_from(value).ok())
                .or_else(|| {
                    (value_kind(&predicate["right"]) == Some("toughnessOf")
                        && value_kind(&predicate["right"]["object"]) == Some("candidate"))
                    .then(|| printed_stat(card.toughness.as_deref()))
                })
            else {
                return false;
            };
            compare_integers(left, predicate["operator"].as_str(), right)
        }
        Some("compare")
            if value_kind(&predicate["left"]) == Some("toughnessOf")
                && value_kind(&predicate["left"]["object"]) == Some("candidate") =>
        {
            let left = printed_stat(card.toughness.as_deref());
            let Some(right) = integer_value(&predicate["right"])
                .and_then(|value| i32::try_from(value).ok())
                .or_else(|| {
                    (value_kind(&predicate["right"]) == Some("powerOf")
                        && value_kind(&predicate["right"]["object"]) == Some("candidate"))
                    .then(|| printed_stat(card.power.as_deref()))
                })
            else {
                return false;
            };
            compare_integers(left, predicate["operator"].as_str(), right)
        }
        None if predicate.is_null() => true,
        _ => false,
    }
}

/// One lazy Boolean evaluator. Legacy leaves are genuinely Infallible;
/// checked roles keep their own error type and never convert it to false.
pub(super) fn try_evaluate_predicate<E>(
    predicate: &Value,
    leaf: &mut impl FnMut(&Value) -> Result<bool, E>,
) -> Result<bool, E> {
    match super::value_kind(predicate) {
        Some("and" | "or") => {
            let Some(values) = predicate["operands"].as_array() else {
                return Ok(false);
            };
            let conjunction = super::value_kind(predicate) == Some("and");
            for value in values {
                let result = try_evaluate_predicate(value, leaf)?;
                if result != conjunction {
                    return Ok(result);
                }
            }
            Ok(conjunction)
        }
        Some("not") => Ok(!try_evaluate_predicate(&predicate["operand"], leaf)?),
        None if predicate.is_null() => Ok(true),
        _ => leaf(predicate),
    }
}

/// Eager parameter preparation over exactly the same structural algebra.
pub(super) fn try_map_predicate_leaves(
    predicate: &Value,
    depth: usize,
    leaf: &mut impl FnMut(&Value) -> Result<Value, super::EngineError>,
) -> Result<Value, super::EngineError> {
    if depth >= 64 {
        return Err(super::EngineError::new(
            "object query nesting exceeds supported depth",
        ));
    }
    let mut result = predicate.clone();
    match super::value_kind(predicate) {
        Some("and" | "or") => {
            let values = predicate["operands"]
                .as_array()
                .ok_or_else(|| super::EngineError::new("invalid object query operands"))?;
            result["operands"] = Value::Array(
                values
                    .iter()
                    .map(|v| try_map_predicate_leaves(v, depth + 1, leaf))
                    .collect::<Result<Vec<_>, _>>()?,
            );
            Ok(result)
        }
        Some("not") => {
            let operand = predicate
                .get("operand")
                .ok_or_else(|| super::EngineError::new("missing object query NOT operand"))?;
            result["operand"] = try_map_predicate_leaves(operand, depth + 1, leaf)?;
            Ok(result)
        }
        None if predicate.is_null() => Ok(result),
        _ => leaf(predicate),
    }
}

/// `controlledBy` (CR 110.2, 113.8): the stack object's controller is the
/// role relative to the player choosing the targets (`you control`, `you
/// don't control`, `an opponent controls`).
pub(super) const STACK_OBJECT_CONTROLLER: &str = "controlledBy";

/// `sourceMatches` (CR 113.7): the object that generated the stack object (a
/// spell is its own source) matches `where`. A source still on the
/// battlefield is read with its effective characteristics; a departed one
/// with the characteristics captured as it left (CR 113.7a, 608.2h), and
/// otherwise with the card the stack object carries.
pub(super) const STACK_OBJECT_SOURCE: &str = "sourceMatches";

/// The candidate filter of a declared stack-item target (`target spell or
/// ability that targets you or a creature you control`): the shared
/// stack-item filter leaves, and the `targets` relation of each stack object
/// to its own chosen targets (CR 115.1). Only the declared-target consumer
/// evaluates the relation (`stack_item_candidate_matches`); trigger
/// selectors keep the plain stack-item validator.
pub(super) fn stack_item_candidate_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("targets") => super::object_predicate_eval::targets_atom_supported(filter),
        Some(STACK_OBJECT_CONTROLLER) => {
            super::object_predicate_eval::controller_role_supported(&filter["controller"])
        }
        // The source is read as a permanent while it is on the battlefield
        // and as its last known card otherwise: both views must accept it.
        Some(STACK_OBJECT_SOURCE) => {
            super::permanent_filter_supported(&filter["where"])
                && super::card_filter_supported(&filter["where"])
        }
        Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(stack_item_candidate_filter_supported)
        }),
        _ => super::stack_item_filter_supported(filter),
    }
}

impl GameEngine {
    /// One stack object as a declared stack-item target candidate, read
    /// relative to `controller_id` (the player choosing the targets, when
    /// they are chosen and when they are rechecked on resolution).
    pub(super) fn stack_item_candidate_matches(
        &self,
        object: &StackObject,
        filter: &Value,
        controller_id: &str,
    ) -> bool {
        match value_kind(filter) {
            Some("targets") => self.stack_object_targets_match(object, filter, controller_id),
            Some(STACK_OBJECT_CONTROLLER) => super::object_predicate_eval::role_matches(
                filter["controller"].as_str(),
                &object.controller,
                controller_id,
            ),
            Some(STACK_OBJECT_SOURCE) => self.stack_object_source_matches(object, &filter["where"]),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().all(|operand| {
                    self.stack_item_candidate_matches(object, operand, controller_id)
                })
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().any(|operand| {
                    self.stack_item_candidate_matches(object, operand, controller_id)
                })
            }),
            _ => super::matches_stack_item_filter(object, filter),
        }
    }
}

impl GameEngine {
    /// CR 113.7, 113.7a: the source of a stack object matches `filter`. An
    /// ability's source on the battlefield (the same incarnation) is read
    /// with its effective characteristics; a source that left with the
    /// characteristics captured as it left; otherwise (a spell, or a source
    /// whose departure captured nothing) the card the stack object carries.
    fn stack_object_source_matches(&self, object: &StackObject, filter: &Value) -> bool {
        let live = self
            .permanent_position(&object.card.instance_id)
            .map(|(player, index)| &self.state.players[player].battlefield[index]);
        let input = super::source_lki::source_object_input(object, live);
        if input.on_battlefield {
            return self.permanent_matches_effective_filter(input.card, filter);
        }
        let printed = |atom: &Value| {
            matches_object_predicate(DefinitionView::new(&input.card.definition), atom)
        };
        match self.departed_characteristics(input.card) {
            Some(snapshot) => snapshot.matches(filter, &printed),
            None => printed(filter),
        }
    }
}

fn printed_stat(value: Option<&str>) -> i32 {
    value
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "object_predicate_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "object_subtype_domain_tests.rs"]
mod subtype_domain_tests;

#[cfg(test)]
#[path = "object_query_relations_runtime_tests.rs"]
mod object_query_relations_runtime_tests;
