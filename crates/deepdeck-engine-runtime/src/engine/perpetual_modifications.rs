//! Perpetual modifications (Alchemy digital rules): characteristic changes
//! that belong to the card itself and follow it across every zone change.
//!
//! A perpetual change is an ordinary characteristic primitive whose
//! `duration` is `{"kind":"perpetual"}` (`modifyPowerToughness`,
//! `setBasePowerToughness`, `setPower`, `grantKeyword`, `grantAbility`), or
//! `incorporateManaCost`, which adds mana symbols to the card's mana cost
//! (so also its colors and mana value). Type changes (`addCardType`,
//! `setCardTypes`, an added creature subtype of `modifySubtypeSet`) rewrite
//! the card's type line, and `installLoseAllAbilities` removes every ability
//! the card had when the change began (later perpetual grants still apply,
//! CR 613.7 timestamp order). The affected cards are locked in
//! when the effect begins (CR 611.2c) and may be in any zone: hand,
//! library, graveyard, exile, the command zone or the battlefield.
//!
//! Each card records one aggregated provenance marker
//! (`perpetualCharacteristics`) among its printed rules, holding the printed
//! values it started from and every perpetual change in order. The current
//! definition and the printed definition the zone-change reset restores
//! both carry the marker and the changed values, so a card that leaves the
//! battlefield, is cast, bounced or milled keeps its perpetual changes while
//! every other battlefield-only effect ends (CR 400.7). The zone-change
//! hook (`card_zone_transition.rs`) re-renders the values from the marker
//! after the reset, which makes them independent of how the reset rebuilt
//! the definition.
//!
//! Stat changes apply in their layers: a perpetual base set (layer 7b)
//! replaces the printed base, and perpetual deltas (layer 7c) are added to
//! it; a base set of another effect keeps the perpetual delta
//! (`statics/layers.rs`). A card whose faces are rebuilt from a transform
//! face list refuses a stat or mana-cost change explicitly instead of
//! losing it at its next face change. Intensify is not modelled here.
use super::*;

/// The provenance marker of a card's perpetual changes.
pub(in crate::engine) const PERPETUAL_MARKER: &str = "perpetualCharacteristics";

/// Whether an effect is a perpetual change, routed to the characteristic
/// layer domain whatever primitive kind it uses.
pub(in crate::engine) fn routes_effect(effect: &Value) -> bool {
    value_kind(effect) == Some("incorporateManaCost")
        || value_kind(&effect["duration"]) == Some("perpetual")
}

fn object_supported(object: &Value) -> bool {
    matches!(value_kind(object), Some("self" | "abilitySource"))
        || target_reference_supported(object)
        || object_expression_supported(object)
}

fn granted_rule_supported(rule: &Value) -> bool {
    triggered_rule_supported(rule)
        || activated_rule_supported(rule)
        || mana_rule_supported(rule)
        || keyword_rule_supported(rule)
        || (value_kind(rule) == Some("staticAbility") && rule_supported(rule))
}

/// The card types a perpetual type change may write (CR 205.2a).
const PERPETUAL_CARD_TYPES: [&str; 7] = [
    "Artifact",
    "Battle",
    "Creature",
    "Enchantment",
    "Kindred",
    "Land",
    "Planeswalker",
];

/// The supertypes a rewritten type line keeps in front of its card types
/// (CR 205.4a).
const SUPERTYPES: [&str; 7] = [
    "Basic",
    "Elite",
    "Host",
    "Legendary",
    "Ongoing",
    "Snow",
    "World",
];

fn perpetual_card_type(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|card_type| PERPETUAL_CARD_TYPES.contains(&card_type))
}

/// The rule kinds that are abilities (CR 113.1): the rules a perpetual
/// ability loss removes. Characteristic markers, frame markers and the
/// perpetual marker itself are not abilities and stay.
fn is_ability_rule(rule: &Value) -> bool {
    matches!(
        value_kind(rule),
        Some(
            "spellAbility"
                | "activatedAbility"
                | "triggeredAbility"
                | "staticAbility"
                | "manaAbility"
                | "replacementEffect"
                | "keywordAbility"
                | "keywordAbilityGroup"
                | "cantBlock"
                | "deathtouch"
                | "defender"
                | "doubleStrike"
                | "firstStrike"
                | "flying"
                | "haste"
                | "hexproof"
                | "lifelink"
                | "menace"
                | "prowess"
                | "reach"
                | "trample"
                | "shroud"
                | "vigilance"
                | "firebending"
        )
    )
}

/// Whether a perpetual change can execute. Every other primitive kind with
/// a perpetual lifetime (a color change, a subtype removal or replacement)
/// stays explicitly unsupported.
pub(in crate::engine) fn supports_effect(effect: &Value) -> bool {
    value_kind(&effect["duration"]) == Some("perpetual")
        && object_supported(&effect["object"])
        && match value_kind(effect) {
            Some("modifyPowerToughness" | "setBasePowerToughness") => {
                numeric_expression_supported(&effect["power"])
                    && numeric_expression_supported(&effect["toughness"])
            }
            Some("setPower") => numeric_expression_supported(&effect["power"]),
            Some("grantKeyword") => {
                effect["keyword"]
                    .as_str()
                    .is_some_and(|keyword| keyword_kind_supported(&json!({ "kind": keyword })))
                    || (value_kind(&effect["keyword"]) == Some("chosenOption")
                        && effect_domains::chosen_keyword_operand_supported(&effect["keyword"]))
            }
            // CR 205.1b: the card keeps its other types.
            Some("addCardType") => {
                perpetual_card_type(&effect["cardType"])
                    && effect["retainExistingTypes"].as_bool() == Some(true)
            }
            // CR 205.1a: the new card types replace the old ones.
            Some("setCardTypes") => effect["cardTypes"]
                .as_array()
                .is_some_and(|types| !types.is_empty() && types.iter().all(perpetual_card_type)),
            // `becomes a Goat in addition to its other types`: only an added
            // creature subtype is a perpetual type-line change.
            Some("modifySubtypeSet") => {
                effect["subtypeClass"].as_str() == Some("creature")
                    && effect["mode"].as_str() == Some("add")
                    && effect["subtypes"].as_array().is_some_and(|subtypes| {
                        !subtypes.is_empty()
                            && subtypes.iter().all(|subtype| {
                                subtype.as_str().is_some_and(|name| {
                                    super::object_predicate::is_creature_subtype(name)
                                })
                            })
                    })
            }
            Some("installLoseAllAbilities") => true,
            Some("grantAbility") => granted_rule_supported(&effect["ability"]),
            Some("incorporateManaCost") => effect["manaCost"]
                .as_str()
                .and_then(parse_fixed_mana_requirement_checked)
                .is_some_and(|requirement| !requirement.is_empty()),
            _ => false,
        }
}

/// The empty marker of a definition: the printed values every perpetual
/// change is computed from.
fn initial_marker(definition: &CardDefinition) -> Value {
    json!({
        "kind": PERPETUAL_MARKER,
        "printedPower": definition.power,
        "printedToughness": definition.toughness,
        "printedManaCost": definition.mana_cost,
        "power": 0,
        "toughness": 0,
        "basePower": null,
        "baseToughness": null,
        "printedTypeLine": definition.type_line,
        "incorporated": [],
        "typeChanges": [],
        "abilitiesLost": false,
        "rules": [],
    })
}

fn marker_index(definition: &CardDefinition) -> Option<usize> {
    definition
        .printed_rules()
        .iter()
        .position(|rule| value_kind(rule) == Some(PERPETUAL_MARKER))
}

/// The perpetual power/toughness deltas (layer 7c) of a card, added after
/// a base set of another effect (layer 7b) replaces the card's base.
pub(in crate::engine) fn stat_delta(definition: &CardDefinition) -> (i32, i32) {
    marker_index(definition).map_or((0, 0), |index| {
        let marker = &definition.printed_rules()[index];
        (
            marker["power"]
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0),
            marker["toughness"]
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0),
        )
    })
}

/// Whether the card's faces are rebuilt from a transform face list.
fn rebuilds_faces(definition: &CardDefinition) -> bool {
    definition
        .printed_rules()
        .iter()
        .any(|rule| value_kind(rule) == Some("rulesMarker") && rule.get("transformFaces").is_some())
}

fn push_unique(words: &mut Vec<String>, word: &str) {
    if !words
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(word))
    {
        words.push(word.to_string());
    }
}

/// The type line a sequence of perpetual type changes produces from the
/// printed one, applied in timestamp order (CR 613.7). Supertypes stay in
/// front; an added card type follows the existing ones.
fn rewritten_type_line(printed: &str, changes: &[Value]) -> Result<String, EngineError> {
    let (left, right) = split_type_line(printed).unwrap_or((printed, ""));
    let mut supertypes = Vec::new();
    let mut card_types = Vec::new();
    for word in left.split_whitespace() {
        if SUPERTYPES
            .iter()
            .any(|supertype| supertype.eq_ignore_ascii_case(word))
        {
            supertypes.push(word.to_string());
        } else {
            card_types.push(word.to_string());
        }
    }
    let mut subtypes = right
        .split_whitespace()
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    for change in changes {
        match value_kind(change) {
            Some("addCardType") => {
                let card_type = change["cardType"].as_str().ok_or_else(|| {
                    EngineError::new("a perpetual card type addition names a type")
                })?;
                push_unique(&mut card_types, card_type);
            }
            Some("setCardTypes") => {
                card_types.clear();
                for card_type in change["cardTypes"].as_array().into_iter().flatten() {
                    let card_type = card_type
                        .as_str()
                        .ok_or_else(|| EngineError::new("a perpetual card type set names types"))?;
                    push_unique(&mut card_types, card_type);
                }
            }
            Some("addSubtypes") => {
                for subtype in change["subtypes"].as_array().into_iter().flatten() {
                    let subtype = subtype.as_str().ok_or_else(|| {
                        EngineError::new("a perpetual subtype addition names subtypes")
                    })?;
                    push_unique(&mut subtypes, subtype);
                }
            }
            _ => {
                return Err(EngineError::new(
                    "an unknown perpetual type change reached rendering",
                ));
            }
        }
    }
    let left = supertypes
        .into_iter()
        .chain(card_types)
        .collect::<Vec<_>>()
        .join(" ");
    Ok(if subtypes.is_empty() {
        left
    } else {
        format!("{left} \u{2014} {}", subtypes.join(" "))
    })
}

fn stat_component(
    printed: &Value,
    base: &Value,
    delta: &Value,
) -> Result<Option<String>, EngineError> {
    let delta = delta.as_i64().unwrap_or(0);
    let base = match (base.as_i64(), printed.as_str()) {
        (Some(base), _) => base,
        (None, None) => {
            // A card without power/toughness keeps none (it has no stat a
            // delta could change until another effect gives it one).
            return Ok(None);
        }
        (None, Some(printed)) => printed.trim().parse::<i64>().map_err(|_| {
            EngineError::new("a perpetual stat change of a card with a non-numeric printed stat")
        })?,
    };
    Ok(Some((base + delta).to_string()))
}

/// Writes the values the marker determines onto the definition: stats,
/// mana cost and every perpetually granted rule. Idempotent.
fn render(definition: &mut CardDefinition) -> Result<(), EngineError> {
    let Some(index) = marker_index(definition) else {
        return Ok(());
    };
    let marker = definition.printed_rules()[index].clone();
    let stats_changed = marker["power"].as_i64() != Some(0)
        || marker["toughness"].as_i64() != Some(0)
        || !marker["basePower"].is_null()
        || !marker["baseToughness"].is_null();
    if stats_changed {
        definition.power = stat_component(
            &marker["printedPower"],
            &marker["basePower"],
            &marker["power"],
        )?;
        definition.toughness = stat_component(
            &marker["printedToughness"],
            &marker["baseToughness"],
            &marker["toughness"],
        )?;
    }
    let incorporated = marker["incorporated"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !incorporated.is_empty() {
        let printed = marker["printedManaCost"].as_str().unwrap_or_default();
        if parse_mana_symbols(printed)
            .iter()
            .any(|symbol| symbol.eq_ignore_ascii_case("X"))
        {
            return Err(EngineError::new(
                "incorporating mana into a mana cost with X",
            ));
        }
        let mut cost = parse_mana_requirement(printed)
            .ok_or_else(|| EngineError::new("a printed mana cost the mana parser reads"))?;
        for added in &incorporated {
            let added = added
                .as_str()
                .and_then(parse_fixed_mana_requirement_checked)
                .ok_or_else(|| EngineError::new("incorporated mana of fixed symbols"))?;
            cost.add(&added);
        }
        definition.mana_cost = cost.as_mana_cost();
    }
    let type_changes = marker["typeChanges"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !type_changes.is_empty() {
        let printed = marker["printedTypeLine"].as_str().ok_or_else(|| {
            EngineError::new("a perpetual type change without a printed type line")
        })?;
        definition.type_line = rewritten_type_line(printed, &type_changes)?;
    }
    for rule in marker["rules"].as_array().into_iter().flatten() {
        if !definition.printed_rules().contains(rule) {
            definition.printed_rules_mut().push(rule.clone());
        }
    }
    Ok(())
}

/// Removes every ability of a card whose marker records a perpetual loss
/// (the perpetual grants recorded after it are rendered again). Run when
/// the loss begins and after a zone change rebuilt the definition, never on
/// a later render: an effect of the current object that granted an ability
/// after the loss keeps it until the object changes zones.
fn strip_lost_abilities(definition: &mut CardDefinition) {
    let lost = marker_index(definition).is_some_and(|index| {
        definition.printed_rules()[index]["abilitiesLost"].as_bool() == Some(true)
    });
    if lost {
        definition
            .printed_rules_mut()
            .retain(|rule| !is_ability_rule(rule));
    }
}

/// Records one resolved change on a definition and renders it.
fn apply_to_definition(definition: &mut CardDefinition, change: &Value) -> Result<(), EngineError> {
    let printed_type_line = definition.type_line.clone();
    let index = match marker_index(definition) {
        Some(index) => index,
        None => {
            let marker = initial_marker(definition);
            definition.printed_rules_mut().push(marker);
            definition.printed_rules().len() - 1
        }
    };
    let marker = &mut definition.printed_rules_mut()[index];
    let add = |field: &Value, amount: &Value| -> Value {
        Value::from(field.as_i64().unwrap_or(0) + amount.as_i64().unwrap_or(0))
    };
    match value_kind(change) {
        Some("modifyPowerToughness") => {
            marker["power"] = add(&marker["power"], &change["power"]);
            marker["toughness"] = add(&marker["toughness"], &change["toughness"]);
        }
        Some("setBasePowerToughness") => {
            // A later base set replaces the earlier one (CR 613.7); the
            // deltas still apply after it (layer 7c).
            marker["basePower"] = change["power"].clone();
            marker["baseToughness"] = change["toughness"].clone();
        }
        Some("setPower") => {
            marker["basePower"] = change["power"].clone();
        }
        Some("grantKeyword" | "grantAbility") => {
            if let Some(rules) = marker["rules"].as_array_mut() {
                rules.push(change["rule"].clone());
            }
        }
        Some("incorporateManaCost") => {
            if let Some(incorporated) = marker["incorporated"].as_array_mut() {
                incorporated.push(change["manaCost"].clone());
            }
        }
        Some("addCardType" | "setCardTypes" | "addSubtypes") => {
            // A marker written before type changes existed starts its type
            // history from the current type line.
            if marker["printedTypeLine"].is_null() {
                marker["printedTypeLine"] = Value::from(printed_type_line.clone());
            }
            if !marker["typeChanges"].is_array() {
                marker["typeChanges"] = json!([]);
            }
            if let Some(changes) = marker["typeChanges"].as_array_mut() {
                changes.push(change.clone());
            }
        }
        Some("loseAllAbilities") => {
            // CR 613.7: the loss removes every ability the card has now,
            // perpetual grants included; a later grant is kept.
            marker["abilitiesLost"] = Value::Bool(true);
            marker["rules"] = json!([]);
        }
        _ => {
            return Err(EngineError::new(format!(
                "unsupported perpetual change reached execution: {}",
                value_kind(change).unwrap_or("missingKind")
            )));
        }
    }
    if value_kind(change) == Some("loseAllAbilities") {
        strip_lost_abilities(definition);
    }
    render(definition)
}

/// Applies one resolved change to a card in any zone: to its current
/// definition and to the printed definition the zone-change reset
/// restores, so the change follows the card.
fn apply_to_card(card: &mut CardInstance, change: &Value) -> Result<(), EngineError> {
    let changes_values = matches!(
        value_kind(change),
        Some(
            "modifyPowerToughness"
                | "setBasePowerToughness"
                | "setPower"
                | "incorporateManaCost"
                | "addCardType"
                | "setCardTypes"
                | "addSubtypes"
                | "loseAllAbilities"
        )
    );
    if changes_values && rebuilds_faces(&card.definition) {
        return Err(EngineError::new(
            "a perpetual stat, type, ability-loss or mana-cost change of a card whose faces are rebuilt",
        ));
    }
    apply_to_definition(&mut card.definition, change)?;
    if let Some(printed) = card.printed_definition.as_mut() {
        apply_to_definition(printed, change)?;
    }
    Ok(())
}

/// The zone-change hook (`card_zone_transition.rs`): after the reset
/// restored the printed definition, the perpetual changes are rendered
/// again from the marker the card carries (or, when the reset rebuilt the
/// definition without it, from the printed definition's marker).
pub(in crate::engine) fn retain_after_zone_change(
    card: &mut CardInstance,
) -> Result<(), EngineError> {
    if marker_index(&card.definition).is_none() {
        let Some(marker) = card.printed_definition.as_ref().and_then(|printed| {
            marker_index(printed).map(|index| printed.printed_rules()[index].clone())
        }) else {
            return Ok(());
        };
        card.definition.printed_rules_mut().push(marker);
    }
    strip_lost_abilities(&mut card.definition);
    render(&mut card.definition)
}

impl GameEngine {
    /// The card with `instance_id` in any zone, including a spell's card on
    /// the stack.
    fn card_in_any_zone_mut(&mut self, instance_id: &str) -> Option<&mut CardInstance> {
        let in_player_zone = self.state.players.iter().position(|player| {
            player
                .battlefield
                .iter()
                .chain(&player.hand)
                .chain(&player.library)
                .chain(&player.graveyard)
                .chain(&player.exile)
                .chain(&player.command_zone)
                .any(|card| card.instance_id == instance_id)
        });
        if let Some(player_index) = in_player_zone {
            let player = &mut self.state.players[player_index];
            return player
                .battlefield
                .iter_mut()
                .chain(player.hand.iter_mut())
                .chain(player.library.iter_mut())
                .chain(player.graveyard.iter_mut())
                .chain(player.exile.iter_mut())
                .chain(player.command_zone.iter_mut())
                .find(|card| card.instance_id == instance_id);
        }
        self.state
            .stack
            .iter_mut()
            .filter(|object| object.ability_kind.is_none())
            .map(|object| &mut object.card)
            .find(|card| card.instance_id == instance_id)
    }

    /// The cards a perpetual change affects, locked in when it begins (CR
    /// 611.2c), in whatever zone they are.
    fn perpetual_object_ids(
        &self,
        object: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<String>, EngineError> {
        if matches!(value_kind(object), Some("self" | "abilitySource")) {
            return Ok(vec![stack_object.card.instance_id.clone()]);
        }
        if target_reference_supported(object) {
            return Ok(self
                .resolve_target(object, stack_object, bindings)
                .and_then(|target| match target {
                    TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                        Some(instance_id)
                    }
                    TargetRef::Player { .. } | TargetRef::StackObject { .. } => None,
                })
                .into_iter()
                .collect());
        }
        self.resolve_runtime_object_ids_checked(object, stack_object, bindings, decisions)
    }

    /// The change with every amount fixed as the effect begins (CR 611.2c)
    /// and every granted rule complete.
    fn resolved_perpetual_change(
        &self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Value, EngineError> {
        let amount = |field: &str, label: &'static str| {
            self.checked_runtime_numeric_expression(
                &effect[field],
                stack_object,
                bindings,
                decisions,
                label,
            )
        };
        Ok(match value_kind(effect) {
            Some("modifyPowerToughness") => json!({
                "kind": "modifyPowerToughness",
                "power": amount("power", "perpetual.modifyPowerToughness.power")?,
                "toughness": amount("toughness", "perpetual.modifyPowerToughness.toughness")?,
            }),
            Some("setBasePowerToughness") => json!({
                "kind": "setBasePowerToughness",
                "power": amount("power", "perpetual.setBasePowerToughness.power")?,
                "toughness": amount("toughness", "perpetual.setBasePowerToughness.toughness")?,
            }),
            Some("setPower") => json!({
                "kind": "setPower",
                "power": amount("power", "perpetual.setPower.power")?,
            }),
            Some("grantKeyword") => {
                // CR 608.2d: a `your choice of` keyword is the one chosen
                // when the effect resolved.
                let keyword = match effect_domains::chosen_keyword(&effect["keyword"], decisions)? {
                    Some(chosen) => Value::from(chosen),
                    None => effect["keyword"].clone(),
                };
                json!({
                    "kind": "grantKeyword",
                    "rule": {
                        "kind": "keywordAbility",
                        "source": { "kind": "self" },
                        "ability": { "kind": keyword },
                    },
                })
            }
            Some("addCardType") => json!({
                "kind": "addCardType",
                "cardType": effect["cardType"],
            }),
            Some("setCardTypes") => json!({
                "kind": "setCardTypes",
                "cardTypes": effect["cardTypes"],
            }),
            Some("modifySubtypeSet") => json!({
                "kind": "addSubtypes",
                "subtypes": effect["subtypes"],
            }),
            Some("installLoseAllAbilities") => json!({ "kind": "loseAllAbilities" }),
            Some("grantAbility") => json!({
                "kind": "grantAbility",
                "rule": effect["ability"],
            }),
            Some("incorporateManaCost") => json!({
                "kind": "incorporateManaCost",
                "manaCost": effect["manaCost"],
            }),
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported perpetual change reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        })
    }

    /// Executes one perpetual change on every affected card. A card that is
    /// no longer anywhere is a rules no-op.
    pub(in crate::engine) fn execute_perpetual_modification(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        if !supports_effect(effect) {
            return Err(EngineError::new(format!(
                "unsupported perpetual change reached execution: {}",
                value_kind(effect).unwrap_or("missingKind")
            )));
        }
        let change = self.resolved_perpetual_change(effect, stack_object, bindings, decisions)?;
        let instance_ids =
            self.perpetual_object_ids(&effect["object"], stack_object, bindings, decisions)?;
        for instance_id in instance_ids {
            let Some(card) = self.card_in_any_zone_mut(&instance_id) else {
                continue;
            };
            apply_to_card(card, &change)?;
            self.record_event(
                "perpetuallyChanged",
                Some(stack_object.controller.clone()),
                Some(instance_id),
                json!({ "change": change }),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "perpetual_modifications_tests.rs"]
mod tests;
