//! Lowering of the shared characteristic-change frame into independent
//! primitive characteristic changes, each applied to the same object in
//! Oracle order and in its own layer (CR 613.1a-f, 613.4b):
//!
//! - layer 1: `becomeCopyOfPermanent` (CR 707.2);
//! - layer 4: `addCardType` (types retained, CR 205.1b) or `setCardTypes`
//!   (CR 205.1a), then `modifySubtypeSet` (`add`, `replace` or `all`) per
//!   subtype class, a chosen subtype reading its resolution decision;
//! - layer 5: `setColors` (CR 105.3), a chosen color set reading its decision,
//!   or `addColors` for `in addition to its other colors`;
//! - layer 6: `grantKeyword` / `grantAbility` / `removeKeywordsFromPermanents`
//!   / ability loss;
//! - layer 7b: `setBasePowerToughness` with shared numeric expressions, or
//!   `setPower` for the base power alone;
//! - layer 7d: `switchPowerToughness` (CR 613.4d);
//! - supertypes (CR 205.4): `addPermanentCharacteristics` for a lasting
//!   change of one target, `addSupertype` in a copy's exceptions;
//! - a copy's name (CR 707.9b): `setName` in its exceptions only.
use super::super::*;
use crate::oracle::contextual_binding::RESOLUTION_CREATURE_TYPE_DECISION;

/// The one typed duration of a characteristic change (CR 611.2a-b): none
/// (indefinite), until end of turn, until the controller's next turn, a
/// watched state, or `perpetually`. Every primitive of the change carries
/// it; a primitive whose runtime cannot end it refuses it below.
fn lower_become_types_duration(duration: Option<&EffectDurationNode>) -> Option<Value> {
    match duration {
        None => Some(json!({ "kind": "permanent" })),
        Some(EffectDurationNode::UntilEndOfCurrentTurn) => {
            Some(json!({ "kind": "untilEndOfCurrentTurn" }))
        }
        // CR 611.2a: ends as the controller's next turn begins.
        Some(EffectDurationNode::UntilNextTurn {
            player: LocalPlayerReference::Controller,
        }) => Some(json!({ "kind": "untilNextTurn", "player": controller() })),
        // CR 611.2b: a watched state ends the change; the runtime records
        // one watch per changed object (`engine/condition_durations.rs`).
        Some(EffectDurationNode::WhileSourceControlled) => {
            Some(json!({ "kind": "whileSourceControlled" }))
        }
        Some(EffectDurationNode::WhileSourceTapped) => Some(json!({ "kind": "whileSourceTapped" })),
        Some(EffectDurationNode::WhileSourceOnBattlefield) => {
            Some(json!({ "kind": "whileSourceOnBattlefield" }))
        }
        Some(EffectDurationNode::WhileAffectedObjectHasCounter(counter)) => Some(json!({
            "kind": "whileAffectedObjectHasCounter",
            "counter": counter.as_str(),
        })),
        // `perpetually`: the change is the card's own, in every zone
        // (`engine/perpetual_modifications.rs`).
        Some(EffectDurationNode::Perpetual) => Some(json!({ "kind": "perpetual" })),
        // CR 511.3, 503.1: turn-structure windows the engine watches
        // (`engine/condition_durations.rs`).
        Some(EffectDurationNode::UntilEndOfCombat) => Some(json!({ "kind": "untilEndOfCombat" })),
        Some(EffectDurationNode::UntilNextUpkeep {
            player: LocalPlayerReference::Controller,
        }) => Some(json!({ "kind": "untilNextUpkeep", "player": controller() })),
        Some(
            EffectDurationNode::UntilNextUpkeep { .. }
            | EffectDurationNode::UntilNextTurn { .. }
            | EffectDurationNode::UntilEndOfNextTurn { .. }
            | EffectDurationNode::Indefinite
            | EffectDurationNode::DuringCreatedTurn
            // Only a control change watches a conjunction of windows so far.
            | EffectDurationNode::WhileAll(_),
        ) => None,
    }
}

/// Whether a lowered type-change duration is a watched state window (CR
/// 611.2b) rather than a turn lifetime or none.
fn watched_type_change_duration(duration: &Value) -> bool {
    matches!(
        duration["kind"].as_str(),
        Some(
            "whileSourceControlled"
                | "whileSourceTapped"
                | "whileSourceOnBattlefield"
                | "whileAffectedObjectHasCounter"
                | "untilEndOfCombat"
                | "untilNextUpkeep"
        )
    )
}

/// CR 205.1b: `[creature types] artifact creature` retains every prior card
/// type and every prior non-creature subtype.
fn names_artifact_creature(card_types: &[ObjectCardType]) -> bool {
    card_types.contains(&ObjectCardType::Artifact) && card_types.contains(&ObjectCardType::Creature)
}

/// The five color symbols of `all colors` (CR 105.1).
const ALL_COLOR_SYMBOLS: [&str; 5] = ["W", "U", "B", "R", "G"];

/// One base power/toughness component: a literal, `X` (a decision the
/// sequence's `where X` or the face's mana X binds) or another expression of
/// the shared numeric lowering.
fn lower_stat_component(expression: &NumericExpression) -> Result<Value, &'static str> {
    if let NumericExpression::Atom(NumericAtom::Integer(value)) = expression
        && i32::try_from(*value).is_err()
    {
        return Err("a base power/toughness representable by runtime i32 quantities");
    }
    lower_numeric_expression(expression)
        .ok_or("a base power/toughness expression the shared numeric lowering represents")
}

/// The copiable-value modifications of a characteristic change (CR 707.9b),
/// with no object and no duration: the same operation kinds as a resolved
/// change, so a copy's `except` list and a `becomes` share one vocabulary.
/// The copiable-value exceptions of a copy as the engine's modification
/// list (CR 707.9b): the characteristic changes, then `isn't legendary`.
/// The one lowering of every copy's exceptions; an empty list is none.
pub(in crate::oracle::canonical) fn lower_copy_exception_list(
    exceptions: &TokenCopyExceptionsNode,
) -> Result<Vec<Value>, &'static str> {
    if exceptions.retains_this_ability {
        return Err("a copy of the ability's own object for `has this ability`");
    }
    lower_copied_value_changes(exceptions)
}

/// The copiable-value modifications of the exceptions, without the
/// retained ability their parent lowers itself.
fn lower_copied_value_changes(
    exceptions: &TokenCopyExceptionsNode,
) -> Result<Vec<Value>, &'static str> {
    if !exceptions.entry_counters.is_empty() {
        return Err("counters only on a copy that enters the battlefield");
    }
    let mut except = match &exceptions.changes {
        Some(changes) => lower_copiable_characteristic_changes(changes)?,
        None => Vec::new(),
    };
    if exceptions.not_legendary {
        except.push(json!({ "kind": "removeSupertype", "supertype": "Legendary" }));
    }
    if exceptions.no_mana_cost {
        except.push(json!({ "kind": "removeManaCost" }));
    }
    Ok(except)
}

/// A stack copy's exceptions (CR 707.10): `None` without any, else the
/// shared modification list; an unsupported change is a lowering failure.
pub(in crate::oracle::canonical) fn lower_stack_copy_exceptions(
    cursor: &mut OracleTokenCursor<'_>,
    exceptions: &TokenCopyExceptionsNode,
) -> MachineResult<Option<Value>> {
    cursor.enter("lower.copy-stack-object.exceptions");
    let except = lower_copy_exception_list(exceptions).map_err(|expected| cursor.fail(expected))?;
    Ok((!except.is_empty()).then(|| Value::Array(except)))
}

pub(in crate::oracle::canonical) fn lower_copiable_characteristic_changes<Subject>(
    node: &BecomeTypesNode<Subject>,
) -> Result<Vec<Value>, &'static str> {
    let mut operations = Vec::new();
    if node.chosen_subtype.is_some()
        || node.copy_of.is_some()
        || node.characteristics.loses_all_abilities
        || !node.characteristics.lost_keywords.is_empty()
        || !node.characteristics.lost_abilities.is_empty()
        || node.characteristics.all_creature_types
        || node.characteristics.loses_all_creature_types
        || node.characteristics.base_power.is_some()
        || node.characteristics.switches_power_toughness
    {
        return Err("copiable-value exceptions the token copy supports");
    }
    // CR 707.9b: the stated name and supertypes are copiable values.
    if let Some(name) = &node.copy_name {
        operations.push(json!({ "kind": "setName", "name": name }));
    }
    for supertype in &node.supertypes {
        operations.push(json!({ "kind": "addSupertype", "supertype": supertype.ir_name() }));
    }
    for card_type in &node.card_types {
        operations.push(json!({ "kind": "addCardType", "cardType": card_type.ir_name() }));
    }
    if !node.subtypes.is_empty() {
        // CR 205.1a: without `in addition to its other types`, stated
        // creature types replace the copied creature types (`except it's a
        // 4/4 black Zombie`); a replaced card type or land type has no
        // copiable-value operation here.
        let kind = if node.retention.retains_prior_types() {
            "addSubtypes"
        } else if node.card_types.is_empty()
            && node
                .subtypes
                .iter()
                .all(|subtype| matches!(subtype, TypeChangeSubtype::Creature(_)))
        {
            "setCreatureSubtypes"
        } else {
            return Err("an additive type exception, or replacing creature types only");
        };
        operations.push(json!({
            "kind": kind,
            "subtypes": node.subtypes.iter().map(|subtype| subtype.ir_name()).collect::<Vec<_>>(),
        }));
    }
    match &node.colors {
        None => {}
        Some(ColorComplementNode::Colors(colors)) => operations.push(json!({
            // CR 105.3: `in addition to its other colors` adds to the
            // copied colors.
            "kind": if node.characteristics.colors_retained { "addColors" } else { "setColors" },
            "colors": colors.colors.iter().map(|color| color.ir_symbol()).collect::<Vec<_>>(),
        })),
        Some(ColorComplementNode::AllColors) => operations.push(json!({
            "kind": "setColors",
            "colors": ALL_COLOR_SYMBOLS,
        })),
        Some(ColorComplementNode::Chosen(_)) => {
            return Err("a stated color set in a copy exception");
        }
    }
    for keyword in &node.characteristics.keywords {
        operations.push(json!({ "kind": "grantKeyword", "keyword": keyword.canonical_name() }));
    }
    for ability in &node.characteristics.abilities {
        operations.push(json!({ "kind": "grantAbility", "ability": ability.rule }));
    }
    if let Some(statistics) = node.base_power_toughness() {
        operations.push(json!({
            "kind": "setBasePowerToughness",
            "power": lower_stat_component(&statistics.power)?,
            "toughness": lower_stat_component(&statistics.toughness)?,
        }));
    }
    Ok(operations)
}

/// `binding_id` names the locked-in set of a collection subject: every
/// primitive of one effect affects the objects selected when it begins
/// (CR 611.2c), even if an earlier primitive changes what the query matches.
/// `copy` is the lowered object of `becomes a copy of OBJECT`.
pub(in crate::oracle::canonical) fn lower_become_types_to_object(
    node: &BecomeTypesNode<PermanentOperandNode>,
    object: &Value,
    copy: Option<&Value>,
    binding_id: &str,
) -> Result<Vec<Value>, &'static str> {
    lower_become_types_to_object_in_scope(node, object, copy, binding_id, None)
}

/// The same lowering when the change's own declared subject is the target
/// slot `subject_binding` of the program: a possessive `its` in a stated
/// amount (`with power and toughness each equal to its mana value`) reads
/// that object, determined once as the effect begins (CR 608.2h).
pub(in crate::oracle::canonical) fn lower_become_types_to_object_in_scope(
    node: &BecomeTypesNode<PermanentOperandNode>,
    object: &Value,
    copy: Option<&Value>,
    binding_id: &str,
    subject_binding: Option<TargetBinding>,
) -> Result<Vec<Value>, &'static str> {
    let subject_slot = match (&node.objects, subject_binding, object["id"].as_str()) {
        (PermanentOperandNode::Targets(targets), Some(binding), Some(id))
            if object["kind"] == "chosenTarget" && targets.slots.len() == 1 =>
        {
            Some(NumericTargetSlot {
                binding,
                target_id: id.to_string(),
                selector: targets.slots[0].selector.clone(),
                requires_post_zone_change_lki: false,
            })
        }
        _ => None,
    };
    let stat_component = |expression: &NumericExpression| match &subject_slot {
        // The shared target lowering also refuses a literal beyond i32.
        Some(slot) => lower_numeric_expression_for_targets(expression, std::slice::from_ref(slot))
            .map_err(|_| "a base power/toughness amount that reads the changed object"),
        None => lower_stat_component(expression),
    };
    let mut effects = Vec::new();
    let locked_set;
    let object = if matches!(
        object["kind"].as_str(),
        Some("chosenTarget" | "self" | "abilitySource")
    ) {
        object
    } else {
        effects.push(json!({ "kind": "bind", "id": binding_id, "value": object }));
        locked_set = json!({ "kind": "boundObjects", "binding": binding_id });
        &locked_set
    };
    let duration = lower_become_types_duration(node.duration.as_ref()).ok_or(
        "a characteristic-change duration the runtime can end (`until end of turn`, `until your next turn`, a watched state or none)",
    )?;
    if node.copy_name.is_some() {
        // A name is stated only by a copy's exceptions (CR 707.9b).
        return Err("a name change stated only as a copy exception");
    }
    // `in addition to its other colors` adds colors in layer 5 with its own
    // timestamp (CR 105.3, 613.1e) instead of setting them.
    let color_kind = if node.characteristics.colors_retained {
        "addColors"
    } else {
        "setColors"
    };
    let single_object = matches!(
        object["kind"].as_str(),
        Some("chosenTarget" | "self" | "abilitySource")
    );
    let until_end_of_turn = duration["kind"] == "untilEndOfCurrentTurn";
    if node.copy_of.is_some()
        && (watched_type_change_duration(&duration) || duration["kind"] == "untilNextTurn")
    {
        // The copy runtime ends a copy only with the turn; another window
        // would otherwise be dropped and the copy would last indefinitely.
        return Err("a copy effect lasting until end of turn or indefinitely");
    }
    if node.copy_of.is_some() {
        // CR 707.2: layer 1 copies the copiable values; the copy effect has
        // no other characteristic of its own.
        let copy = copy.ok_or("the lowered object of `becomes a copy of`")?;
        // CR 707.9b: `except it has this ability` keeps the resolving
        // ability; every other exception changes the copied values.
        let (retains, except) = match node.copy_exceptions.as_deref() {
            Some(exceptions) => (
                exceptions.retains_this_ability,
                lower_copied_value_changes(exceptions)?,
            ),
            None => (false, Vec::new()),
        };
        let mut effect = json!({
            "kind": "becomeCopyOfPermanent",
            "object": object,
            "copy": copy,
            "retainResolvingAbility": retains,
        });
        if !except.is_empty() {
            effect["except"] = Value::Array(except);
        }
        if duration["kind"] == "untilEndOfCurrentTurn" {
            effect["duration"] = duration.clone();
        }
        effects.push(effect);
    }
    let retains_prior = node.retention.retains_prior_types();
    let artifact_creature = names_artifact_creature(&node.card_types);
    if node.characteristics.loses_all_abilities {
        effects.push(json!({
            "kind": if duration["kind"] == "permanent" {
                "loseAllAbilitiesPermanently"
            } else {
                "installLoseAllAbilities"
            },
            "object": object,
            "duration": duration,
        }));
    }
    // CR 613.1f: one stated ability removed from the object. Only the source
    // itself, indefinitely: the runtime removes the rule from that object.
    for lost in &node.characteristics.lost_abilities {
        if !matches!(object["kind"].as_str(), Some("self" | "abilitySource"))
            || duration["kind"] != "permanent"
        {
            return Err("a stated ability the source loses indefinitely");
        }
        effects.push(json!({
            "kind": "removeAbility",
            "object": object,
            "ability": lost.rule,
            "duration": duration,
        }));
    }
    if !node.characteristics.lost_keywords.is_empty() {
        effects.push(json!({
            "kind": "removeKeywordsFromPermanents",
            "objects": object,
            "keywords": node
                .characteristics
                .lost_keywords
                .iter()
                .map(|keyword| keyword.canonical_name())
                .collect::<Vec<_>>(),
            "duration": duration,
        }));
    }
    if node
        .card_types
        .iter()
        .any(|card_type| matches!(card_type, ObjectCardType::Kindred))
    {
        return Err("a card type the type-change primitives support");
    }
    if retains_prior || artifact_creature {
        for card_type in &node.card_types {
            effects.push(json!({
                "kind": "addCardType",
                "object": object,
                "cardType": card_type.ir_name(),
                "retainExistingTypes": true,
                "duration": duration,
            }));
        }
    } else if !node.card_types.is_empty() {
        effects.push(json!({
            "kind": "setCardTypes",
            "object": object,
            "cardTypes": node
                .card_types
                .iter()
                .map(|card_type| card_type.ir_name())
                .collect::<Vec<_>>(),
            "duration": duration,
        }));
    }
    if !TypeChangeSubtype::all_classified(&node.subtypes) {
        return Err("creature or basic land subtypes in a type change");
    }
    let mode = if retains_prior { "add" } else { "replace" };
    for (class, subtypes) in [
        (
            "creature",
            node.subtypes
                .iter()
                .filter(|subtype| matches!(subtype, TypeChangeSubtype::Creature(_)))
                .map(|subtype| subtype.ir_name())
                .collect::<Vec<_>>(),
        ),
        (
            "land",
            node.subtypes
                .iter()
                .filter(|subtype| matches!(subtype, TypeChangeSubtype::BasicLand(_)))
                .map(|subtype| subtype.ir_name())
                .collect::<Vec<_>>(),
        ),
    ] {
        if !subtypes.is_empty() {
            effects.push(json!({
                "kind": "modifySubtypeSet",
                "object": object,
                "subtypeClass": class,
                "mode": mode,
                "subtypes": subtypes,
                "duration": duration,
            }));
        }
    }
    if node.chosen_subtype == Some(ChosenSubtypeClass::ProgramChoice) {
        // `becomes that type`: the program's earlier type choice. It reads
        // the shared chosen-type decision; the effect sequence proves the
        // producer precedes it and rebinds a land-type producer's class.
        effects.push(json!({
            "kind": "modifySubtypeSet",
            "object": object,
            "subtypeClass": "creature",
            "mode": mode,
            "subtypes": decision_result(RESOLUTION_CREATURE_TYPE_DECISION),
            "duration": duration,
        }));
    } else if let Some(ChosenSubtypeClass::ProgramChoiceOrdinal(ordinal)) = node.chosen_subtype {
        // `becomes the second chosen type`: the coordinated type choice of
        // that rank; the effect sequence binds the class and decision.
        effects.push(json!({
            "kind": "modifySubtypeSet",
            "object": object,
            "subtypeClass": "creature",
            "mode": mode,
            "subtypes": decision_result(
                &super::resolution_type_choice::ordinal_chosen_type_placeholder(ordinal),
            ),
            "duration": duration,
        }));
    } else if let Some(chosen) = node.chosen_subtype {
        // The controller chooses as the effect resolves (CR 608.2d); the
        // subtype change reads that decision.
        let (choice, class) = if chosen == ChosenSubtypeClass::CreatureType {
            ("chooseCreatureType", "creature")
        } else {
            ("chooseBasicLandType", "land")
        };
        let id = format!("{binding_id}:chosenSubtype");
        effects.push(json!({ "kind": choice, "id": id, "player": controller() }));
        effects.push(json!({
            "kind": "modifySubtypeSet",
            "object": object,
            "subtypeClass": class,
            "mode": mode,
            "subtypes": decision_result(&id),
            "duration": duration,
        }));
    }
    if node.characteristics.all_creature_types {
        effects.push(json!({
            "kind": "modifySubtypeSet",
            "object": object,
            "subtypeClass": "creature",
            "mode": "all",
            "duration": duration,
        }));
    }
    if node.characteristics.loses_all_creature_types {
        // CR 205.3m, 613.1d: the creature subtype set becomes empty in layer
        // 4, after characteristic-defining abilities such as changeling.
        effects.push(json!({
            "kind": "modifySubtypeSet",
            "object": object,
            "subtypeClass": "creature",
            "mode": "none",
            "duration": duration,
        }));
    }
    match &node.colors {
        None => {}
        Some(ColorComplementNode::Colors(colors)) => effects.push(json!({
            "kind": color_kind,
            "object": object,
            "colors": colors.colors.iter().map(|color| color.ir_symbol()).collect::<Vec<_>>(),
            "duration": duration,
        })),
        Some(ColorComplementNode::AllColors) => effects.push(json!({
            "kind": color_kind,
            "object": object,
            "colors": ALL_COLOR_SYMBOLS,
            "duration": duration,
        })),
        Some(ColorComplementNode::Chosen(count)) => {
            let id = format!("{binding_id}:chosenColors");
            effects.push(json!({
                "kind": "chooseColors",
                "id": id,
                "player": controller(),
                "minimum": integer(1),
                "maximum": integer(match count {
                    ChosenColorCount::One => 1,
                    ChosenColorCount::OneOrMore => 5,
                }),
            }));
            effects.push(json!({
                "kind": color_kind,
                "object": object,
                "colors": decision_result(&id),
                "duration": duration,
            }));
        }
    }
    for keyword in &node.characteristics.keywords {
        effects.push(json!({
            "kind": "grantKeyword",
            "object": object,
            "keyword": keyword.canonical_name(),
            "duration": duration,
        }));
    }
    for ability in &node.characteristics.abilities {
        if !super::keyword_grant::quoted_ability_grantable(&ability.rule, object, &duration) {
            return Err("a quoted ability the runtime can grant to this object for this duration");
        }
        effects.push(json!({
            "kind": "grantAbility",
            "object": object,
            "ability": ability.rule,
            "duration": duration,
        }));
    }
    if let Some(statistics) = node.base_power_toughness() {
        effects.push(json!({
            "kind": "setBasePowerToughness",
            "object": object,
            "power": stat_component(&statistics.power)?,
            "toughness": stat_component(&statistics.toughness)?,
            "duration": duration,
        }));
    }
    if let Some(power) = &node.characteristics.base_power {
        // CR 613.4b: the base power alone; the runtime keeps one object's
        // temporary base power until the turn ends.
        // `perpetually`: the card's own base power (Alchemy), in every zone.
        if !(single_object && (until_end_of_turn || duration["kind"] == "perpetual")) {
            return Err("a base power of one object until end of turn");
        }
        effects.push(json!({
            "kind": "setPower",
            "object": object,
            "power": stat_component(power)?,
            "duration": duration,
        }));
    }
    if node.characteristics.switches_power_toughness {
        // CR 613.4d: applied after every other power/toughness effect.
        if !until_end_of_turn {
            return Err("a power/toughness switch until end of turn");
        }
        effects.push(json!({
            "kind": "switchPowerToughness",
            "object": object,
            "duration": duration,
        }));
    }
    if !node.supertypes.is_empty() {
        // CR 205.4: the supertypes are added; the runtime records a lasting
        // addition on one declared target only.
        if !(object["kind"] == "chosenTarget" && duration["kind"] == "permanent") {
            return Err("a lasting supertype addition to one declared target");
        }
        effects.push(json!({
            "kind": "addPermanentCharacteristics",
            "object": object,
            "supertypes": node
                .supertypes
                .iter()
                .map(|supertype| supertype.ir_name())
                .collect::<Vec<_>>(),
        }));
    }
    // CR 611.2a: every primitive the runtime ends as the controller's next
    // turn begins; the copy, base-power, switch and supertype primitives
    // refuse that window above.
    if duration["kind"] == "untilNextTurn"
        && !effects.iter().all(|effect| {
            matches!(
                effect["kind"].as_str(),
                Some(
                    "bind"
                        | "removeKeywordsFromPermanents"
                        | "installLoseAllAbilities"
                        | "addCardType"
                        | "setCardTypes"
                        | "modifySubtypeSet"
                        | "chooseCreatureType"
                        | "chooseBasicLandType"
                        | "chooseColors"
                        | "setColors"
                        | "addColors"
                        | "grantKeyword"
                        | "grantAbility"
                        | "setBasePowerToughness"
                )
            )
        })
    {
        return Err(
            "a characteristic change whose every primitive the runtime ends as the next turn begins",
        );
    }
    Ok(effects)
}

/// The runtime removes every ability of an object that lost all abilities,
/// including ones granted later (CR 613.7 would keep a later grant). Until
/// layer-6 effects carry timestamps, a grant after the loss is refused.
pub(in crate::oracle::canonical) fn no_grant_after_ability_loss(effects: &[Value]) -> bool {
    let mut lost = Vec::new();
    for effect in effects {
        match effect["kind"].as_str() {
            Some("installLoseAllAbilities" | "loseAllAbilitiesPermanently") => {
                lost.push(&effect["object"]);
            }
            Some("grantKeyword" | "grantAbility") if lost.contains(&&effect["object"]) => {
                return false;
            }
            _ => {}
        }
    }
    true
}

/// The declared slot of an object subject whose domain reaches the stack
/// (`target spell`, `target spell or permanent`, CR 115.1): the action's own
/// scalar slot, or the slot of the earlier action a coordinated predicate's
/// bound reference names. `None` for every subject the ordinary permanent
/// lowering owns.
pub(in crate::oracle::canonical) fn stack_object_subject_slot<'a>(
    operand: &'a PermanentOperandNode,
    effects: &'a [LocalEffectNode],
) -> Option<&'a TargetSlot> {
    let (targets, slot_index) = match operand {
        PermanentOperandNode::Targets(targets) => (targets, 0),
        PermanentOperandNode::BoundReference(PermanentEffectReference::Target(binding)) => {
            let declared = match effects.get(binding.effect_index)? {
                LocalEffectNode::BecomeTypes(node) => &node.objects,
                LocalEffectNode::RuleChange(rule) => rule.objects()?,
                _ => return None,
            };
            let PermanentOperandNode::Targets(targets) = declared else {
                return None;
            };
            (targets, binding.slot_index)
        }
        _ => return None,
    };
    if targets.slots.len() != 1 {
        return None;
    }
    let slot = targets.slots.get(slot_index)?;
    (slot.cardinality.maximum == 1
        && slot.count.is_none()
        && !selector_guarantees_permanent(&slot.selector)
        && validate_spell_or_permanent_target(&slot.selector).is_ok())
    .then_some(slot)
}

/// Lowers the object subject of a predicate defined for a spell (a color
/// change, a counter prohibition): a declared stack-reaching slot is one
/// `chooseTargets` declaration over the shared spell/permanent projection,
/// bound like any declared slot so a coordinated predicate's reference reads
/// it; every other operand is the ordinary permanent subject.
#[allow(clippy::too_many_arguments)]
pub(in crate::oracle::canonical) fn lower_spell_or_permanent_subject(
    cursor: &mut OracleTokenCursor<'_>,
    operand: &PermanentOperandNode,
    effect_index: usize,
    target_base_ids: &[&str],
    used_base_ids: &mut Vec<&'static str>,
    decisions: &mut Vec<Value>,
    bindings: &mut Vec<(TargetBinding, String)>,
) -> MachineResult<Vec<Value>> {
    let PermanentOperandNode::Targets(targets) = operand else {
        return lower_ordinary_permanent_subject(
            cursor,
            operand,
            effect_index,
            false,
            target_base_ids,
            used_base_ids,
            decisions,
            bindings,
        );
    };
    let [slot] = targets.slots.as_slice() else {
        return lower_ordinary_permanent_subject(
            cursor,
            operand,
            effect_index,
            false,
            target_base_ids,
            used_base_ids,
            decisions,
            bindings,
        );
    };
    if selector_guarantees_permanent(&slot.selector) {
        return lower_ordinary_permanent_subject(
            cursor,
            operand,
            effect_index,
            false,
            target_base_ids,
            used_base_ids,
            decisions,
            bindings,
        );
    }
    cursor.enter("lower.stack-object-subject.target-slot");
    cursor.require(
        slot.cardinality.maximum == 1 && slot.count.is_none(),
        "one declared spell or permanent",
    )?;
    let (base, candidates) = lower_spell_or_permanent_slot_candidates(slot).ok_or_else(|| {
        cursor.fail("a spell/permanent target projection without unproved numeric stack filters")
    })?;
    let ordinal = used_base_ids
        .iter()
        .filter(|candidate| **candidate == base)
        .count();
    let total = target_base_ids
        .iter()
        .filter(|candidate| **candidate == base)
        .count()
        .max(ordinal + 1);
    let id = super::effect_sequence::target_id_for_ordinal(base, ordinal, total);
    used_base_ids.push(base);
    decisions.push(target_decision(
        &id,
        candidates,
        i64::from(slot.cardinality.minimum),
        i64::from(slot.cardinality.maximum),
    ));
    bindings.push((
        TargetBinding {
            effect_index,
            slot_index: 0,
        },
        id.clone(),
    ));
    Ok(vec![chosen_target(&id)])
}

/// `OBJECT can't be countered [DURATION]` (CR 701.6): one rule on the
/// declared stack object, lasting while it is on the stack or until the end
/// of the turn. Any other subject or window is refused.
pub(in crate::oracle::canonical) fn lower_counter_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
    objects: Vec<Value>,
    duration: Option<&EffectDurationNode>,
) -> MachineResult<Vec<Value>> {
    cursor.enter("lower.rule-change.counter-prohibition");
    let duration = match duration {
        None => json!({ "kind": "whileOnStack" }),
        Some(EffectDurationNode::UntilEndOfCurrentTurn) => {
            json!({ "kind": "untilEndOfCurrentTurn" })
        }
        Some(_) => {
            return Err(cursor.fail(
                "a counter-prohibition window the runtime ends (`this turn` or while on the stack)",
            ));
        }
    };
    objects
        .into_iter()
        .map(|object| {
            cursor.require(
                object["kind"] == "chosenTarget",
                "one declared spell whose countering is prohibited",
            )?;
            Ok(json!({
                "kind": "preventStackObjectCountering",
                "object": object,
                "duration": duration.clone(),
            }))
        })
        .collect()
}

#[cfg(test)]
#[path = "become_types_tests.rs"]
mod tests;
