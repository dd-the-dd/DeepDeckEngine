//! Object-predicate atoms of the shared object query that read game state
//! rather than an object's definition: combat block status and the turn's
//! event log, and the relation of a stack object to its own targets.
//!
//! The parser owns their grammar (`blocked creature`, `unblocked creature`,
//! `spell that targets a creature you control`) and lowers each one to a
//! typed atom; every engine consumer of such a filter evaluates it here
//! through one implementation. A consumer without that state (a static
//! selector matched without the engine, a spell filter read from a card
//! definition) refuses these atoms in its validator rather than reading
//! them as false.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{
    CardInstance, GameEngine, GameStep, PrintedRules, SelectionConstraint, StackObject, TargetRef,
    integer_value, mana_value, matches_stack_filter, permanent_filter_supported,
    stack_filter_supported, value_kind,
};

/// `owned by PLAYER` (CR 108.3): a relation of a permanent to the player
/// who owns it, as in `each player gains control of all creatures they
/// own`. Its `player` is one singular player reference, resolved against
/// the resolving ability (so a performer's `you` is that performer) into
/// `playerIds` when the collection is prepared; it has no object anchor and
/// a static selector, which has no resolving ability, cannot prepare it.
pub(super) const OWNED_BY: &str = "ownedBy";

pub(super) fn owned_by_relation_supported(atom: &Value) -> bool {
    value_kind(atom) == Some(OWNED_BY)
        && super::singular_player_reference_supported(&atom["player"])
        && atom.as_object().is_some_and(|object| {
            object
                .keys()
                .all(|key| matches!(key.as_str(), "kind" | "player" | "playerIds" | "anchorIds"))
        })
}

/// `with the greatest|least PROPERTY among QUERY` (CR 107.1): a superlative
/// ranking of the candidate within a population of permanents. It reads the
/// whole battlefield, so it is prepared once before the candidates are
/// enumerated: `extremeIds` lists every member of the population holding the
/// extreme value (ties are all members, as the reminder text of Topple says).
/// The population is the query's permanents on the battlefield, those the
/// ability's controller controls, or, per candidate, those its own
/// controller controls. A member without the property (a noncreature's
/// power) is not ranked; an empty population has no member.
pub(super) const EXTREMUM_AMONG: &str = "extremumAmong";

pub(super) fn extremum_among_supported(atom: &Value) -> bool {
    value_kind(atom) == Some(EXTREMUM_AMONG)
        && matches!(
            atom["property"].as_str(),
            Some("power" | "toughness" | "manaValue")
        )
        && matches!(atom["extreme"].as_str(), Some("greatest" | "least"))
        && matches!(
            atom["population"].as_str(),
            Some("battlefield" | "abilityController" | "candidateController")
        )
        && (atom["where"].is_null() || permanent_filter_supported(&atom["where"]))
        && atom.as_object().is_some_and(|object| {
            object.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "kind"
                        | "property"
                        | "extreme"
                        | "population"
                        | "where"
                        | "extremeIds"
                        | "anchorIds"
                )
            })
        })
}

/// Whether `kind` is a combat block-status atom this module evaluates.
pub(super) fn combat_block_status_kind(kind: &str) -> bool {
    matches!(kind, "isBlocked" | "isUnblockedAttacker")
}

/// `goaded` (CR 701.15b): a goad effect applies to the permanent now.
pub(super) const IS_GOADED: &str = "isGoaded";
/// `transformed` (CR 712.3): the back face of a double-faced permanent is up.
pub(super) const IS_TRANSFORMED: &str = "isTransformed";
/// `face-up` (CR 708.2): the object is not face down.
pub(super) const IS_FACE_UP: &str = "isFaceUp";
/// `double-faced` (CR 712.1): a printed two-faced card.
pub(super) const IS_DOUBLE_FACED: &str = "isDoubleFaced";
/// `suspended` (CR 702.62b): a card in exile with suspend and a time counter.
pub(super) const IS_SUSPENDED: &str = "isSuspended";

/// Whether `kind` is an object-state atom of a battlefield permanent this
/// module evaluates from the permanent itself (`goaded`, `transformed`,
/// `face-up`, `double-faced`).
pub(super) fn permanent_state_status_kind(kind: &str) -> bool {
    matches!(
        kind,
        IS_GOADED | IS_TRANSFORMED | IS_FACE_UP | IS_DOUBLE_FACED
    )
}

/// Whether `kind` is an object-state atom of a card outside the battlefield
/// that only a consumer knowing the card instance can answer (`suspended`,
/// `face-up` in exile); `double-faced` is printed and needs no instance.
pub(super) fn card_instance_status_kind(kind: &str) -> bool {
    matches!(kind, IS_SUSPENDED | IS_FACE_UP | CARD_HAS_COUNTER)
}

/// `with a void counter on it` of a card outside the battlefield (CR 122.1:
/// a card in exile can have counters): the shared `hasCounter` atom, read
/// from the card instance's counters. A permanent answers it itself.
pub(super) const CARD_HAS_COUNTER: &str = "hasCounter";

/// The `hasCounter` atom shape: an optional counter name and optional
/// non-negative bounds.
fn card_counter_presence_supported(atom: &Value) -> bool {
    atom.as_object().is_some_and(|fields| {
        fields.iter().all(|(key, value)| match key.as_str() {
            "kind" => true,
            "counter" => value.is_string(),
            "minimum" | "maximum" => value.as_u64().is_some(),
            _ => false,
        })
    })
}

/// A card filter whose leaves are definition atoms or card-instance status
/// atoms (`face-up` in exile, `suspended`): a consumer that knows each
/// candidate card instance binds the status leaves before matching
/// (`bind_card_instance_status_leaves`).
pub(super) fn card_filter_with_instance_status_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some(CARD_HAS_COUNTER) => card_counter_presence_supported(filter),
        Some(kind) if card_instance_status_kind(kind) => true,
        Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
            operands
                .iter()
                .all(card_filter_with_instance_status_supported)
        }),
        Some("not") => card_filter_with_instance_status_supported(&filter["operand"]),
        _ => super::support::card_filter_supported(filter),
    }
}

/// A printed double-faced card (CR 712.1): its printed rules carry the faces
/// of a transforming card.
pub(super) fn definition_is_double_faced(definition: &super::CardDefinition) -> bool {
    definition
        .printed_rules()
        .iter()
        .any(|rule| value_kind(rule) == Some("rulesMarker") && rule["transformFaces"].is_array())
}

/// Whether a card-instance status atom occurs anywhere in `filter`.
fn filter_has_card_instance_status(filter: &Value) -> bool {
    match value_kind(filter) {
        Some(kind) if card_instance_status_kind(kind) => true,
        Some("and" | "or") => filter["operands"]
            .as_array()
            .is_some_and(|operands| operands.iter().any(filter_has_card_instance_status)),
        Some("not") => filter_has_card_instance_status(&filter["operand"]),
        _ => false,
    }
}

/// The constant predicate a bound leaf becomes: an empty conjunction holds,
/// an empty disjunction does not.
fn constant_predicate(value: bool) -> Value {
    json!({ "kind": if value { "and" } else { "or" }, "operands": [] })
}

/// A player role relative to the ability controller choosing candidates.
fn player_role_supported(role: &Value) -> bool {
    matches!(
        role.as_str(),
        Some("abilityController" | "opponentOfAbilityController" | "anyPlayer")
    )
}

/// A permanent controller role relative to the ability controller.
pub(super) fn controller_role_supported(role: &Value) -> bool {
    matches!(
        role.as_str(),
        Some("abilityController" | "notAbilityController" | "opponentOfAbilityController")
    )
}

pub(super) fn role_matches(role: Option<&str>, player_id: &str, controller_id: &str) -> bool {
    match role {
        Some("abilityController") => player_id == controller_id,
        // A target-candidate opponent is every other player, as for
        // `isOpponentOf` player candidates.
        Some("opponentOfAbilityController" | "notAbilityController") => player_id != controller_id,
        Some("anyPlayer") => true,
        _ => false,
    }
}

/// `{"kind":"targets", "players"?, "permanents"?, "only"?, "single"?}` (CR
/// 115.1): at least one alternative, each with a role or filter this module
/// evaluates. A permanent filter may hold relations whose anchor the source
/// binds (`that targets this creature`: `isAnchor` of the source), prepared
/// with the candidate filter (`bind_source_relations`). `only`: every
/// target is an alternative; `single`: exactly one distinct target.
pub(super) fn targets_atom_supported(atom: &Value) -> bool {
    let players = atom.get("players");
    let permanents = atom.get("permanents");
    (players.is_some() || permanents.is_some())
        && players.is_none_or(player_role_supported)
        && permanents.is_none_or(|query| {
            query
                .get("controller")
                .is_none_or(controller_role_supported)
                && (query["where"].is_null()
                    || super::object_relation_eval::target_filter_supported_with_relations(
                        &query["where"],
                    ))
        })
        && atom.get("only").is_none_or(Value::is_boolean)
        && atom.get("single").is_none_or(Value::is_boolean)
}

/// The `where` filter of a declared spell target: the stack filter of the
/// spell's characteristics, composed with the `targets` relation of the
/// spell to its own targets. Only the target-candidate consumer evaluates
/// the relation; other spell filters keep their stack-filter validator.
pub(super) fn spell_candidate_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("targets") => targets_atom_supported(filter),
        Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(spell_candidate_filter_supported)
        }),
        Some("not") => spell_candidate_filter_supported(&filter["operand"]),
        _ => {
            stack_filter_supported(filter)
                || spell_decision_comparison(filter).is_some()
                || spell_definition_atom_supported(filter)
        }
    }
}

/// A definition atom of the spell's card that the stack filter does not
/// list (`permanent spell`, `spell with {X} in its mana cost`), read through
/// the shared definition evaluator (`object_predicate.rs`).
fn spell_definition_atom_supported(filter: &Value) -> bool {
    matches!(
        value_kind(filter),
        Some(
            "isPermanentCard"
                | "manaCostContainsX"
                | "historic"
                | "manaValueParity"
                | "hasAbility"
                | "hasManaAbility"
                | "hasActivatedAbility"
                | super::object_predicate::HAS_ADVENTURE
        )
    ) && super::object_predicate::definition_atom_supported(filter)
}

/// `spell with mana value X` (CR 601.2b-c, 202.3e): the candidate spell's
/// mana value compared with a number announced earlier in the same
/// declaration (`decisionResult`) or the source spell's X. Returns the
/// decision id it reads, `None` for another filter.
fn spell_decision_comparison(filter: &Value) -> Option<&str> {
    if value_kind(filter) != Some("compare")
        || value_kind(&filter["left"]) != Some("manaValueOf")
        || value_kind(&filter["left"]["object"]) != Some("candidate")
        || !matches!(
            filter["operator"].as_str(),
            Some(">=" | ">" | "<=" | "<" | "==")
        )
    {
        return None;
    }
    match value_kind(&filter["right"]) {
        Some("decisionResult") => filter["right"]["decisionId"].as_str(),
        Some("sourceCastXValue") => Some("xValue"),
        _ => None,
    }
}

fn compare_with(operator: Option<&str>, left: i32, right: i32) -> bool {
    match operator {
        Some(">=") => left >= right,
        Some(">") => left > right,
        Some("<=") => left <= right,
        Some("<") => left < right,
        Some("==") => left == right,
        _ => false,
    }
}

/// One set constraint (`distinctValues` of names, powers or mana values;
/// `totalAtMost` of one numeric property with a literal bound).
pub(super) fn set_constraint_supported(constraint: &Value) -> bool {
    match value_kind(constraint) {
        Some("distinctValues") => matches!(
            constraint["property"].as_str(),
            Some("name" | "power" | "manaValue")
        ),
        // `with total power 12 or greater` is the lower-bound sibling.
        Some("totalAtMost" | "totalAtLeast") => {
            SetProperty::from_ir(constraint["property"].as_str()).is_some()
                && integer_value(&constraint["value"]).is_some()
        }
        // `with equal toughness`: one value of a numeric property.
        Some("equalValues") => SetProperty::from_ir(constraint["property"].as_str()).is_some(),
        // `that share a creature type` among the chosen set.
        Some("sharedValue") => super::object_relation_eval::shared_set_characteristic_supported(
            constraint["characteristic"].as_str(),
        ),
        _ => false,
    }
}

/// One set constraint of a choice made while an ability resolves (CR
/// 608.2d). Its `totalAtMost` bound may be any numeric expression of the
/// resolution (`total mana value X or less, where X is the total of those
/// results`): it is evaluated once, before the selections are offered
/// (`GameEngine::resolved_set_constraints`). Declared targets keep literal
/// bounds (`set_constraint_supported`).
pub(super) fn resolution_set_constraint_supported(constraint: &Value) -> bool {
    match value_kind(constraint) {
        Some("totalAtMost" | "totalAtLeast") if integer_value(&constraint["value"]).is_none() => {
            SetProperty::from_ir(constraint["property"].as_str()).is_some()
                && super::numeric_expression_supported(&constraint["value"])
        }
        _ => set_constraint_supported(constraint),
    }
}

/// A card-candidate filter of a resolving choice with a characteristic
/// share (`a card with the same name as the sacrificed creature`, CR 201.2):
/// each share leaf's anchor is resolved by the resolving ability
/// (`prepare_runtime_object_filter`), including a described anchor such as
/// a cost-paid object; every other leaf is the printed card filter. A card
/// in a hidden or public zone is a definition with no battlefield relation,
/// so any other relation refuses.
pub(super) fn resolution_card_share_filter_supported(filter: &Value) -> bool {
    fn leaves_supported(filter: &Value) -> bool {
        match value_kind(filter) {
            // An Aura card that could enchant the anchor reads its printed
            // enchant ability (CR 303.4a), whatever zone the card is in.
            Some("sharesCharacteristic" | super::object_relation_eval::COULD_ENCHANT) => {
                super::object_relation_eval::relation_atom_supported(filter)
            }
            Some(kind) if super::object_relation_eval::is_relation_kind(kind) => false,
            Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
                !operands.is_empty() && operands.iter().all(leaves_supported)
            }),
            Some("not") => leaves_supported(&filter["operand"]),
            _ => super::card_filter_supported(filter),
        }
    }
    super::object_relation_eval::filter_has_relation(filter) && leaves_supported(filter)
}

/// `{ kind: allOf, constraints: [...] }`: every listed constraint, each
/// admitted by the consumer's own validator.
pub(super) fn all_of_supported(constraint: &Value, supported: fn(&Value) -> bool) -> bool {
    constraint["constraints"]
        .as_array()
        .is_some_and(|all| !all.is_empty() && all.iter().all(supported))
}

/// One numeric property of a selected object for a set constraint.
#[derive(Clone, Copy)]
enum SetProperty {
    Power,
    Toughness,
    ManaValue,
}

impl SetProperty {
    fn from_ir(raw: Option<&str>) -> Option<Self> {
        match raw? {
            "power" => Some(Self::Power),
            "toughness" => Some(Self::Toughness),
            "manaValue" => Some(Self::ManaValue),
            _ => None,
        }
    }
}

impl GameEngine {
    /// Whether a card definition matches a resolving choice's candidate
    /// filter whose share leaves are prepared
    /// (`resolution_card_share_filter_supported`); every other leaf is the
    /// printed card filter with the resolution's decisions.
    pub(super) fn card_matches_prepared_share_filter(
        &self,
        definition: &super::CardDefinition,
        filter: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        match value_kind(filter) {
            Some(kind) if super::object_relation_eval::is_relation_kind(kind) => self
                .eval_object_relation(
                    filter,
                    super::runtime_object_filter::ObjectFilterView::Definition(
                        super::object_predicate::DefinitionView::new(definition),
                    ),
                ),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().all(|operand| {
                    self.card_matches_prepared_share_filter(definition, operand, decisions)
                })
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().any(|operand| {
                    self.card_matches_prepared_share_filter(definition, operand, decisions)
                })
            }),
            Some("not") => {
                !self.card_matches_prepared_share_filter(definition, &filter["operand"], decisions)
            }
            _ => super::matches_card_filter_with_decisions(definition, filter, decisions),
        }
    }

    /// Prepares an `ownedBy` relation for the resolving ability: its player
    /// resolved now. An unresolved player is an error, never an empty owner.
    pub(super) fn prepare_owned_by_relation(
        &self,
        atom: &Value,
        source: &StackObject,
        bindings: &BTreeMap<String, super::RuntimeBinding>,
    ) -> Result<Value, super::EngineError> {
        let player_id = self
            .resolve_player(&atom["player"], source, bindings)
            .ok_or_else(|| {
                super::EngineError::new("the owner of an ownedBy relation is unresolved")
            })?;
        let mut prepared = atom.clone();
        prepared["playerIds"] = json!([player_id]);
        prepared["anchorIds"] = json!([]);
        Ok(prepared)
    }

    /// A prepared `ownedBy` relation: the permanent's owner is one of its
    /// players. An unprepared relation never matches.
    pub(super) fn permanent_owned_by_relation(
        &self,
        relation: &Value,
        permanent: &CardInstance,
    ) -> bool {
        relation["playerIds"].as_array().is_some_and(|players| {
            players
                .iter()
                .any(|player| player.as_str() == Some(permanent.owner.as_str()))
        })
    }

    /// One ranked property of a permanent; `None` when it has none (CR
    /// 208.3: a noncreature permanent has no power or toughness).
    fn extremum_property(&self, permanent: &CardInstance, property: &str) -> Option<i32> {
        match property {
            "manaValue" => Some(mana_value(&permanent.definition)),
            "power" if self.permanent_is_creature(permanent) => Some(self.current_power(permanent)),
            "toughness" if self.permanent_is_creature(permanent) => {
                Some(self.current_toughness(permanent))
            }
            _ => None,
        }
    }

    /// Prepares an `extremumAmong` atom relative to `controller_id`, the
    /// controller of the ability reading it. `None` for an unsupported atom.
    pub(super) fn prepare_extremum_among(
        &self,
        atom: &Value,
        controller_id: &str,
    ) -> Option<Value> {
        if !extremum_among_supported(atom) {
            return None;
        }
        let property = atom["property"].as_str()?;
        let greatest = atom["extreme"].as_str()? == "greatest";
        let population = atom["population"].as_str()?;
        let members = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| !permanent.flags.get("phasedOut").copied().unwrap_or(false))
            .filter(|permanent| {
                population != "abilityController" || permanent.controller == controller_id
            })
            .filter(|permanent| {
                atom["where"].is_null()
                    || self.permanent_matches_effective_filter(permanent, &atom["where"])
            })
            .filter_map(|permanent| {
                self.extremum_property(permanent, property).map(|value| {
                    (
                        permanent.instance_id.clone(),
                        permanent.controller.clone(),
                        value,
                    )
                })
            })
            .collect::<Vec<_>>();
        // Each group ranks on its own: the whole population, or each
        // controller's permanents for `candidateController`.
        let group_of = |controller: &str| {
            if population == "candidateController" {
                controller.to_string()
            } else {
                String::new()
            }
        };
        let mut extremes = BTreeMap::<String, i32>::new();
        for (_, controller, value) in &members {
            let entry = extremes.entry(group_of(controller)).or_insert(*value);
            *entry = if greatest {
                (*entry).max(*value)
            } else {
                (*entry).min(*value)
            };
        }
        let extreme_ids = members
            .iter()
            .filter(|(_, controller, value)| extremes.get(&group_of(controller)) == Some(value))
            .map(|(id, ..)| Value::String(id.clone()))
            .collect::<Vec<_>>();
        let mut prepared = atom.clone();
        prepared["extremeIds"] = Value::Array(extreme_ids);
        prepared["anchorIds"] = json!([]);
        Some(prepared)
    }

    /// A prepared `extremumAmong` atom: the permanent is a ranked member
    /// holding the extreme value. An unprepared atom never matches.
    pub(super) fn permanent_holds_extremum(
        &self,
        relation: &Value,
        permanent: &CardInstance,
    ) -> bool {
        relation["extremeIds"].as_array().is_some_and(|ids| {
            ids.iter()
                .any(|id| id.as_str() == Some(permanent.instance_id.as_str()))
        })
    }

    /// The object a selection names: a permanent, or a card in another
    /// zone, with whether it is on the battlefield.
    fn selected_object(&self, instance_id: &str) -> Option<(&CardInstance, bool)> {
        match self.permanent_position(instance_id) {
            Some((player, index)) => Some((&self.state.players[player].battlefield[index], true)),
            None => self
                .card_outside_battlefield(instance_id)
                .map(|card| (card, false)),
        }
    }

    /// A selected object's numeric property: the current value of a
    /// permanent, the printed value of a card elsewhere (CR 208.1, 202.3:
    /// `X` is zero off the stack). A power or toughness with no printed
    /// number (`*`) has no value here (`None`), never zero.
    fn selected_numeric_property(&self, instance_id: &str, property: SetProperty) -> Option<i32> {
        let (card, on_battlefield) = self.selected_object(instance_id)?;
        match property {
            SetProperty::ManaValue => Some(mana_value(&card.definition)),
            SetProperty::Power if on_battlefield => Some(self.current_power(card)),
            SetProperty::Toughness if on_battlefield => Some(self.current_toughness(card)),
            SetProperty::Power => card.definition.power.as_deref()?.parse().ok(),
            SetProperty::Toughness => card.definition.toughness.as_deref()?.parse().ok(),
        }
    }

    /// A resolving choice with its computed `totalAtMost` bounds evaluated
    /// for this resolution, so every later reader of the constraints sees a
    /// literal bound. An unevaluable bound is an error, never zero or no
    /// bound. A choice without such a bound is borrowed unchanged.
    pub(super) fn resolved_set_constraints<'a>(
        &self,
        effect: &'a Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, super::RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<std::borrow::Cow<'a, Value>, super::EngineError> {
        let Some(constraints) = effect.get("setConstraints").and_then(Value::as_array) else {
            return Ok(std::borrow::Cow::Borrowed(effect));
        };
        let computed = |constraint: &Value| {
            matches!(value_kind(constraint), Some("totalAtMost" | "totalAtLeast"))
                && integer_value(&constraint["value"]).is_none()
        };
        if !constraints.iter().any(computed) {
            return Ok(std::borrow::Cow::Borrowed(effect));
        }
        let mut resolved = Vec::with_capacity(constraints.len());
        for constraint in constraints {
            if !computed(constraint) {
                resolved.push(constraint.clone());
                continue;
            }
            let bound = self.checked_runtime_numeric_expression(
                &constraint["value"],
                stack_object,
                bindings,
                decisions,
                "set constraint total bound",
            )?;
            let mut literal = constraint.clone();
            literal["value"] = json!({ "kind": "integer", "value": bound });
            resolved.push(literal);
        }
        let mut prepared = effect.clone();
        prepared["setConstraints"] = Value::Array(resolved);
        Ok(std::borrow::Cow::Owned(prepared))
    }

    /// Whether a complete selection satisfies every set constraint of a
    /// choice (`setConstraints`): no two members share a name, power or mana
    /// value (`distinctValues`, CR 201.2 for names), and the members' total
    /// of one property is at most the bound (`totalAtMost`). The validator
    /// admits only these shapes; anything unreadable fails the selection.
    pub(super) fn selection_satisfies(&self, selection: &[String], constraints: &Value) -> bool {
        let Some(constraints) = constraints.as_array() else {
            return false;
        };
        constraints
            .iter()
            .all(|constraint| match value_kind(constraint) {
                Some("distinctValues") => match constraint["property"].as_str() {
                    Some("name") => {
                        let names = selection
                            .iter()
                            .map(|id| {
                                self.selected_object(id)
                                    .map(|(card, _)| card.definition.name.to_ascii_lowercase())
                            })
                            .collect::<Option<Vec<_>>>();
                        names.is_some_and(|names| {
                            names.iter().collect::<BTreeSet<_>>().len() == names.len()
                        })
                    }
                    property => SetProperty::from_ir(property).is_some_and(|property| {
                        selection
                            .iter()
                            .map(|id| self.selected_numeric_property(id, property))
                            .collect::<Option<Vec<_>>>()
                            .is_some_and(|values| {
                                values.iter().collect::<BTreeSet<_>>().len() == values.len()
                            })
                    }),
                },
                Some(kind @ ("totalAtMost" | "totalAtLeast")) => {
                    let (Some(property), Some(bound)) = (
                        SetProperty::from_ir(constraint["property"].as_str()),
                        integer_value(&constraint["value"]),
                    ) else {
                        return false;
                    };
                    selection
                        .iter()
                        .map(|id| self.selected_numeric_property(id, property))
                        .try_fold(0_i64, |total, value| {
                            value.map(|value| total.saturating_add(i64::from(value)))
                        })
                        .is_some_and(|total| {
                            if kind == "totalAtMost" {
                                total <= i64::from(bound)
                            } else {
                                total >= i64::from(bound)
                            }
                        })
                }
                // `with equal toughness` (CR 208.1): every member has the
                // value of the first; an unreadable member fails it.
                Some("equalValues") => SetProperty::from_ir(constraint["property"].as_str())
                    .is_some_and(|property| {
                        selection
                            .iter()
                            .map(|id| self.selected_numeric_property(id, property))
                            .collect::<Option<Vec<_>>>()
                            .is_some_and(|values| values.windows(2).all(|pair| pair[0] == pair[1]))
                    }),
                Some("sharedValue") => {
                    constraint["characteristic"]
                        .as_str()
                        .is_some_and(|characteristic| {
                            self.selection_shares_characteristic(selection, characteristic)
                        })
                }
                _ => false,
            })
    }

    /// What each candidate card has of one printed characteristic, for a
    /// constraint its decision states.
    pub(super) fn stated_card_values(
        &self,
        candidates: &[String],
        read: impl Fn(&super::CardDefinition) -> Vec<String>,
    ) -> BTreeMap<String, Vec<String>> {
        candidates
            .iter()
            .filter_map(|id| {
                let card = self.card_outside_battlefield(id)?;
                Some((id.clone(), read(&card.definition)))
            })
            .collect()
    }

    /// The set constraints of a choice as its decision states them: each
    /// with the value it reads for every candidate, so the chooser can tell
    /// a legal set and an illegal answer is refused before it resolves. The
    /// values are those [`Self::selection_satisfies`] reads; one it cannot
    /// read is left out, and no set holding that candidate is legal.
    pub(super) fn stated_set_constraints(
        &self,
        candidates: &[String],
        constraints: Option<&Value>,
    ) -> Vec<SelectionConstraint> {
        let numbers = |property: &Value| {
            SetProperty::from_ir(property.as_str())
                .map(|property| {
                    candidates
                        .iter()
                        .filter_map(|id| {
                            Some((id.clone(), self.selected_numeric_property(id, property)?))
                        })
                        .collect::<BTreeMap<_, _>>()
                })
                .unwrap_or_default()
        };
        let labels = |property: &Value| {
            if property.as_str() == Some("name") {
                return candidates
                    .iter()
                    .filter_map(|id| {
                        let (card, _) = self.selected_object(id)?;
                        Some((id.clone(), card.definition.name.clone()))
                    })
                    .collect::<BTreeMap<_, _>>();
            }
            numbers(property)
                .into_iter()
                .map(|(id, value)| (id, value.to_string()))
                .collect()
        };
        constraints
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|constraint| {
                let read = &constraint["property"];
                let property = read.as_str().unwrap_or_default().to_string();
                Some(match value_kind(constraint)? {
                    "distinctValues" => SelectionConstraint::DistinctValues {
                        property,
                        values: labels(read),
                    },
                    "equalValues" => SelectionConstraint::EqualValues {
                        property,
                        values: labels(read),
                    },
                    "totalAtMost" => SelectionConstraint::TotalAtMost {
                        property,
                        value: integer_value(&constraint["value"])?,
                        values: numbers(read),
                    },
                    "totalAtLeast" => SelectionConstraint::TotalAtLeast {
                        property,
                        value: integer_value(&constraint["value"])?,
                        values: numbers(read),
                    },
                    "sharedValue" => {
                        let characteristic = constraint["characteristic"].as_str()?;
                        SelectionConstraint::SharedValue {
                            property: characteristic.to_string(),
                            only_between_cards: false,
                            values: self.stated_shared_values(candidates, characteristic),
                        }
                    }
                    _ => return None,
                })
            })
            .collect()
    }

    /// A declared target set against one set constraint (CR 601.2c): every
    /// target is an object (a player has no name or mana value), checked
    /// with the same reader as a resolution choice.
    pub(super) fn target_selection_satisfies_set_constraint(
        &self,
        selection: &[TargetRef],
        constraint: &Value,
    ) -> bool {
        let ids = selection
            .iter()
            .map(|target| match target {
                TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                    Some(instance_id.clone())
                }
                TargetRef::Player { .. } | TargetRef::StackObject { .. } => None,
            })
            .collect::<Option<Vec<_>>>();
        ids.is_some_and(|ids| {
            self.selection_satisfies(&ids, &Value::Array(vec![constraint.clone()]))
        })
    }

    /// `countDistinctPowers` read outside a resolving stack object (an
    /// intervening `if`, a static or activation condition: `you control
    /// three or more creatures with different powers`): the number of
    /// distinct current powers among the player's permanents matching the
    /// filter, read with the same matcher as the resolving count. A source
    /// exclusion needs the source and is not evaluated here (`None`).
    pub(super) fn distinct_power_count(&self, expression: &Value, player_id: &str) -> Option<i32> {
        if expression["excludeSource"].as_bool() == Some(true) {
            return None;
        }
        let player_index = self.player_index(player_id).ok()?;
        let powers = self.state.players[player_index]
            .battlefield
            .iter()
            .filter(|permanent| self.permanent_state_matches(permanent, &expression["where"]))
            .map(|permanent| self.current_power(permanent))
            .collect::<BTreeSet<_>>();
        i32::try_from(powers.len()).ok()
    }

    /// A stack object as a declared target candidate: its characteristics
    /// through the shared stack filter, and the `targets` relation through
    /// its chosen targets, read relative to `controller_id`.
    pub(super) fn spell_candidate_matches(
        &self,
        object: &StackObject,
        filter: &Value,
        controller_id: &str,
    ) -> bool {
        self.spell_candidate_matches_with_decisions(object, filter, controller_id, &BTreeMap::new())
    }

    /// The same candidate test under the decisions the declaring ability
    /// announced so far (`decisions`): a comparison with an announced
    /// number reads it there, and an absent number matches no spell.
    pub(super) fn spell_candidate_matches_with_decisions(
        &self,
        object: &StackObject,
        filter: &Value,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        let recurse = |operand: &Value| {
            self.spell_candidate_matches_with_decisions(object, operand, controller_id, decisions)
        };
        match value_kind(filter) {
            Some("targets") => self.stack_object_targets_match(object, filter, controller_id),
            Some("and") => filter["operands"]
                .as_array()
                .is_some_and(|operands| operands.iter().all(recurse)),
            Some("or") => filter["operands"]
                .as_array()
                .is_some_and(|operands| operands.iter().any(recurse)),
            Some("not") => !recurse(&filter["operand"]),
            _ => {
                if let Some(decision_id) = spell_decision_comparison(filter) {
                    let Some(right) = decisions
                        .get(decision_id)
                        .and_then(Value::as_i64)
                        .and_then(|value| i32::try_from(value).ok())
                    else {
                        return false;
                    };
                    // CR 202.3e: on the stack, X is the announced value.
                    let left = super::mana_value_with_decisions(
                        &object.card.definition,
                        &object.decisions,
                    );
                    return compare_with(filter["operator"].as_str(), left, right);
                }
                if stack_filter_supported(filter) {
                    return matches_stack_filter(&object.card.definition, filter);
                }
                spell_definition_atom_supported(filter)
                    && super::object_predicate::matches_object_atom(
                        super::object_predicate::DefinitionView::new(&object.card.definition),
                        filter,
                    )
            }
        }
    }

    /// CR 115.1: one of the object's chosen targets is a listed player or a
    /// battlefield permanent matching the listed controller and filter;
    /// with `only`, every chosen target is one and there is at least one;
    /// with `single`, the object has exactly one target, however many of
    /// its target words chose it.
    pub(super) fn stack_object_targets_match(
        &self,
        object: &StackObject,
        atom: &Value,
        controller_id: &str,
    ) -> bool {
        if atom["single"].as_bool() == Some(true) {
            let mut distinct: Vec<&TargetRef> = Vec::new();
            for target in object.targets.values() {
                if !distinct.contains(&target) {
                    distinct.push(target);
                }
            }
            if distinct.len() != 1 {
                return false;
            }
        }
        if atom["only"].as_bool() == Some(true) {
            return !object.targets.is_empty()
                && object
                    .targets
                    .values()
                    .all(|target| self.stack_target_is_alternative(target, atom, controller_id));
        }
        object
            .targets
            .values()
            .any(|target| self.stack_target_is_alternative(target, atom, controller_id))
    }

    /// One chosen target of a stack object is a listed player or a listed
    /// battlefield permanent of the `targets` atom.
    fn stack_target_is_alternative(
        &self,
        target: &TargetRef,
        atom: &Value,
        controller_id: &str,
    ) -> bool {
        match target {
            TargetRef::Player { player_id } => atom
                .get("players")
                .is_some_and(|role| role_matches(role.as_str(), player_id, controller_id)),
            TargetRef::Permanent { instance_id } => atom.get("permanents").is_some_and(|query| {
                self.permanent_position(instance_id)
                    .is_some_and(|(player_index, card_index)| {
                        let permanent = &self.state.players[player_index].battlefield[card_index];
                        query.get("controller").is_none_or(|role| {
                            role_matches(role.as_str(), &permanent.controller, controller_id)
                        }) && (query["where"].is_null()
                            || self.permanent_matches_target_filter(
                                permanent,
                                &query["where"],
                                controller_id,
                            ))
                    })
            }),
            TargetRef::Card { .. } | TargetRef::StackObject { .. } => false,
        }
    }

    /// The object-state atoms of a battlefield permanent read from the
    /// permanent itself: `isGoaded` (CR 701.15b: some goad effect applies to
    /// it now, whatever player goaded it), `isTransformed` (CR 712.3: its
    /// back face is up), `isFaceUp` (CR 708.2: not face down) and
    /// `isDoubleFaced` (CR 712.1: its printed card has two faces). `None`
    /// for any other atom.
    pub(super) fn permanent_state_status_matches(
        &self,
        permanent: &CardInstance,
        kind: &str,
    ) -> Option<bool> {
        let flag = |name: &str| permanent.flags.get(name).copied().unwrap_or(false);
        Some(match kind {
            IS_GOADED => self.goad_source_for(permanent).is_some(),
            IS_TRANSFORMED => flag("transformed"),
            IS_FACE_UP => !flag("faceDown"),
            IS_DOUBLE_FACED => definition_is_double_faced(
                permanent
                    .printed_definition
                    .as_ref()
                    .unwrap_or(&permanent.definition),
            ),
            _ => return None,
        })
    }

    /// The object-state atoms of a card outside the battlefield, read from
    /// the card instance: `isSuspended` (CR 702.62b: in exile, with a
    /// suspend ability and a time counter on it) and `isFaceUp` (CR 406.3:
    /// a card exiled face down is not face up). A card that is not outside
    /// the battlefield, or another atom, is `None`.
    pub(super) fn card_instance_status_matches(
        &self,
        instance_id: &str,
        kind: &str,
    ) -> Option<bool> {
        let zone = self.card_outside_battlefield_zone(instance_id)?;
        let card = self.card_outside_battlefield(instance_id)?;
        Some(match kind {
            IS_SUSPENDED => {
                zone == "exile"
                    && card.counters.get("time").copied().unwrap_or(0) > 0
                    && card.definition.printed_rules().iter().any(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && value_kind(&rule["ability"]) == Some("suspend")
                    })
            }
            IS_FACE_UP => !card.flags.get("faceDown").copied().unwrap_or(false),
            _ => return None,
        })
    }

    /// `filter` with every card-instance status leaf replaced by its value
    /// for `instance_id` (`card_instance_status_matches`). A leaf the
    /// instance cannot answer (the card is not outside the battlefield) is
    /// false for `suspended`; `face-up` stays for the permanent view.
    /// A filter without one is returned unchanged.
    pub(super) fn bind_card_instance_status_leaves<'a>(
        &self,
        instance_id: &str,
        filter: &'a Value,
    ) -> std::borrow::Cow<'a, Value> {
        fn bind(engine: &GameEngine, instance_id: &str, filter: &Value) -> Value {
            match value_kind(filter) {
                // CR 122.1: the counters on the card instance itself; a
                // permanent keeps the atom for its own matcher.
                Some(CARD_HAS_COUNTER) => match engine.card_outside_battlefield(instance_id) {
                    Some(card) => {
                        constant_predicate(super::counter_presence_matches(&card.counters, filter))
                    }
                    None => filter.clone(),
                },
                Some(kind) if card_instance_status_kind(kind) => {
                    match engine.card_instance_status_matches(instance_id, kind) {
                        Some(value) => constant_predicate(value),
                        // A permanent answers `face-up` itself
                        // (`permanent_state_status_matches`).
                        None if kind == IS_FACE_UP => filter.clone(),
                        None => constant_predicate(false),
                    }
                }
                Some("and" | "or") => {
                    let mut bound = filter.clone();
                    if let Some(operands) = filter["operands"].as_array() {
                        bound["operands"] = Value::Array(
                            operands
                                .iter()
                                .map(|operand| bind(engine, instance_id, operand))
                                .collect(),
                        );
                    }
                    bound
                }
                Some("not") => {
                    let mut bound = filter.clone();
                    bound["operand"] = bind(engine, instance_id, &filter["operand"]);
                    bound
                }
                _ => filter.clone(),
            }
        }
        if !filter_has_card_instance_status(filter) {
            return std::borrow::Cow::Borrowed(filter);
        }
        std::borrow::Cow::Owned(bind(self, instance_id, filter))
    }

    /// CR 509.1h: an attacking creature becomes unblocked only once the
    /// declare-blockers step has declared blockers; before then (in the
    /// declare-attackers step) no attacker is blocked or unblocked.
    pub(super) fn blockers_have_been_declared(&self) -> bool {
        matches!(
            self.state.step,
            GameStep::DeclareBlockers | GameStep::CombatDamage
        )
    }

    /// Whether this permanent is an attacking creature in the current combat.
    fn permanent_is_declared_attacker(&self, permanent: &CardInstance) -> bool {
        self.state
            .combat
            .attackers
            .iter()
            .any(|attacker| attacker.attacker_id == permanent.instance_id)
    }

    /// CR 509.1h: an attacking creature becomes blocked once a creature is
    /// declared as its blocker, and it remains blocked for the rest of the
    /// combat even if every creature blocking it leaves combat. The current
    /// block pairs are read first; the turn's `blockerDeclared` events keep
    /// the status of an attacker whose blockers were removed, for the same
    /// incarnation of that attacker only.
    pub(super) fn permanent_is_blocked(&self, permanent: &CardInstance) -> bool {
        if !self.permanent_is_declared_attacker(permanent) {
            return false;
        }
        if self
            .state
            .combat
            .blockers
            .iter()
            .any(|blocker| blocker.attacker_id == permanent.instance_id)
            || self.became_blocked_by_effect(&permanent.instance_id)
        {
            return true;
        }
        let identity = self.object_identity_value(&permanent.instance_id);
        self.state.events.iter().any(|event| {
            event.turn_number == self.state.turn_number
                && event.kind == "blockerDeclared"
                && event.detail["attackerId"].as_str() == Some(permanent.instance_id.as_str())
                && event
                    .detail
                    .get("attackerIdentity")
                    .is_none_or(|recorded| recorded.is_null() || *recorded == identity)
        })
    }

    /// The block status atoms, read for any consumer of a permanent filter:
    /// `isBlocked` and `isUnblockedAttacker` (CR 509.1h), an attacking
    /// creature that is not blocked once blockers have been declared. A blocked attacker whose blockers left
    /// combat stays blocked, so it never becomes unblocked. `None` for any
    /// other atom.
    pub(super) fn combat_block_status_matches(
        &self,
        permanent: &CardInstance,
        kind: &str,
    ) -> Option<bool> {
        match kind {
            "isBlocked" => Some(self.permanent_is_blocked(permanent)),
            "isUnblockedAttacker" => Some(
                self.blockers_have_been_declared()
                    && self.permanent_is_declared_attacker(permanent)
                    && !self.permanent_is_blocked(permanent),
            ),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "object_predicate_eval_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "object_predicate_status_tests.rs"]
mod status_tests;
