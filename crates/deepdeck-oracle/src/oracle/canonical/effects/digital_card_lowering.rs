//! Lowering of the cards a digital card action creates (`conjure`, `draft`,
//! `digital_card_action.rs`). The creation is one `conjureCards` primitive:
//! it creates the cards outside the game, owned by the acting player, and
//! binds them as the result of a decision (`decisionResult`). The shared
//! card move that follows brings exactly those cards into its destination
//! (CR 400.11: they are no game objects until then), so destination,
//! position, entry status, attachment and every later `it` / `that card`
//! come from the existing card-move lowering.
//!
//! ```text
//! conjureCards := { id, player, count, source }
//! source       := namedCard { name }
//!               | duplicate { objects }                 one card per object
//!               | spellbook { book, selection }
//! book         := self | named { name }
//! selection    := random | choice [offered]             draft: offered 3
//! ```
use super::super::*;

/// The `conjureCards` primitive of a created-card choice bound under `id`,
/// with the largest number of cards it can bind when that is a literal.
/// `duplicated` is the lowered object collection of a duplicate and its
/// maximum size.
pub(in crate::oracle::canonical) fn lower_created_cards(
    cursor: &OracleTokenCursor<'_>,
    choice: &HiddenCardChoiceNode,
    created: &CreatedCardSourceNode,
    duplicated: Option<(Value, Option<i64>)>,
    id: &str,
    declarations: TargetlessDeclarationSupport,
) -> MachineResult<(Value, Option<i64>)> {
    let mut cursor = cursor.clone();
    cursor.enter("lower.card-action.created-cards");
    let CardSelectionQuantityNode::Exactly(amount) = &choice.quantity else {
        return Err(cursor.fail("an exact number of created cards"));
    };
    let count = lower_targetless_numeric_expression(amount, declarations)
        .map_err(|error| cursor.fail(error.expectation()))?;
    let literal = match amount {
        NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
        _ => None,
    };
    if let Some(literal) = literal {
        cursor.require(literal > 0, "a positive number of created cards")?;
    }
    let (source, fixed) = match created {
        CreatedCardSourceNode::Named(name) => {
            cursor.enter("lower.card-action.created-cards.named");
            cursor.require(!name.trim().is_empty(), "a conjured card name")?;
            (json!({"kind":"namedCard", "name":name}), literal)
        }
        CreatedCardSourceNode::Duplicate(_) => {
            cursor.enter("lower.card-action.created-cards.duplicate");
            let (objects, objects_maximum) =
                cursor.require_value(duplicated, "the lowered objects a duplicate copies")?;
            // One card per object and per counted duplicate.
            let fixed = literal
                .zip(objects_maximum)
                .and_then(|(count, objects)| count.checked_mul(objects));
            (json!({"kind":"duplicate", "objects":objects}), fixed)
        }
        CreatedCardSourceNode::Spellbook { book, selection } => {
            cursor.enter("lower.card-action.created-cards.spellbook");
            let book = match book {
                SpellbookNode::Source => json!({"kind":"self"}),
                SpellbookNode::Named(name) => json!({"kind":"named", "name":name}),
            };
            let selection = match selection {
                SpellbookSelection::Random => json!({"kind":"random"}),
                SpellbookSelection::Draft => {
                    json!({"kind":"choice", "offered":DRAFT_OFFERED_CARDS})
                }
                SpellbookSelection::Chosen => json!({"kind":"choice"}),
            };
            (
                json!({"kind":"spellbook", "book":book, "selection":selection}),
                literal,
            )
        }
    };
    Ok((
        json!({"kind":"conjureCards", "id":id, "player":controller(),
            "count":count, "source":source}),
        fixed,
    ))
}

/// `a duplicate of each of up to two target nontoken creatures you
/// control`: the declared permanents a duplicate copies, one target
/// decision per slot (CR 115.1, 601.2c), and the largest number of objects
/// they can name. Only a literal count chosen by the controller is read.
pub(in crate::oracle::canonical) fn declare_duplicated_permanents(
    cursor: &OracleTokenCursor<'_>,
    targets: &TargetListNode,
    allocate: &mut dyn FnMut() -> String,
    target_decisions: &mut Vec<Value>,
) -> MachineResult<(Value, Option<i64>)> {
    let mut cursor = cursor.clone();
    cursor.enter("lower.card-action.created-cards.duplicate-targets");
    let mut objects = Vec::new();
    let mut maximum = 0i64;
    for slot in &targets.slots {
        cursor.require(
            slot.count.is_none() && slot.chooser == TargetChooser::Controller,
            "a literal number of duplicated permanents the controller targets",
        )?;
        let (_, candidates) = lower_target_slot_candidates(slot)
            .ok_or_else(|| cursor.fail("a permanent target selector to duplicate"))?;
        let id = allocate();
        target_decisions.push(target_decision(
            &id,
            candidates,
            i64::from(slot.cardinality.minimum),
            i64::from(slot.cardinality.maximum),
        ));
        maximum = maximum.saturating_add(i64::from(slot.cardinality.maximum));
        objects.push(json!({"kind":"chosenTargets", "id":id}));
    }
    cursor.require(!objects.is_empty(), "a declared permanent to duplicate")?;
    let objects = if objects.len() == 1 {
        objects.remove(0)
    } else {
        json!({"kind":"union", "sets":objects})
    };
    Ok((objects, Some(maximum)))
}

/// The lowered lifetime of a perpetual change: the card-identity lifetime
/// the runtime keeps across zone changes (`engine/perpetual_modifications.rs`).
fn perpetual_lifetime(
    cursor: &OracleTokenCursor<'_>,
    lifetime: &EffectDurationNode,
) -> MachineResult<Value> {
    cursor.require(
        *lifetime == EffectDurationNode::Perpetual,
        "the card-identity lifetime of `perpetually`",
    )?;
    Ok(json!({"kind":"perpetual"}))
}

/// The characteristic change of a card subject read by the shared become
/// frame, carried on a placeholder permanent subject: the shared
/// characteristic lowering reads its subject only for a declared target
/// slot, and the card subject here is lowered separately as `object`.
fn card_characteristic_change(
    cursor: &OracleTokenCursor<'_>,
    node: &BecomeTypesNode<()>,
) -> MachineResult<BecomeTypesNode<PermanentOperandNode>> {
    cursor.require(
        node.copy_of.is_none() && node.copy_exceptions.is_none() && node.copy_name.is_none(),
        "no copy effect on a card outside the battlefield",
    )?;
    let mut change = BecomeTypesNode::empty(PermanentOperandNode::Reference(
        LocalObjectReference::SourceSelf,
    ));
    change.power_toughness = node.power_toughness.clone();
    change.colors = node.colors.clone();
    change.supertypes = node.supertypes.clone();
    change.subtypes = node.subtypes.clone();
    change.card_types = node.card_types.clone();
    change.chosen_subtype = node.chosen_subtype.clone();
    change.characteristics = node.characteristics.clone();
    change.retention = node.retention;
    change.duration = node.duration.clone();
    Ok(change)
}

/// `CARDS perpetually CHANGE ...` (`PerpetualCardChangeSetNode`): each
/// change becomes the ordinary characteristic primitive of its layer
/// (`modifyPowerToughness`, `grantKeyword`, `grantAbility`, the become
/// family) or `incorporateManaCost`, every one with the `perpetual`
/// lifetime, applied in Oracle order to the same cards. One declared card
/// is the target reference; any other collection is locked in as the
/// effect begins (CR 611.2c) under `binding_id`, so a change that alters
/// what the collection query matches does not shrink the later changes.
pub(in crate::oracle::canonical) fn lower_perpetual_card_changes(
    cursor: &OracleTokenCursor<'_>,
    node: &PerpetualCardChangeSetNode,
    cards: Value,
    maximum: Option<i64>,
    declarations: TargetlessDeclarationSupport,
    binding_id: &str,
) -> MachineResult<Vec<Value>> {
    let mut cursor = cursor.clone();
    cursor.enter("lower.card-action.perpetual-change");
    let lifetime = perpetual_lifetime(&cursor, &node.lifetime)?;
    let mut effects = Vec::new();
    let kind = cards["kind"].as_str().map(str::to_owned);
    let object = match kind.as_deref() {
        Some("chosenTargets") if maximum == Some(1) => {
            json!({"kind":"chosenTarget", "id":cards["id"].clone()})
        }
        Some("chosenTarget" | "self" | "abilitySource") => cards,
        _ => {
            effects.push(json!({"kind":"bind", "id":binding_id, "value":cards}));
            json!({"kind":"boundObjects", "binding":binding_id})
        }
    };
    for (index, change) in node.changes.iter().enumerate() {
        match change {
            PerpetualCardChangeNode::Stats(stats) => {
                cursor.enter("lower.card-action.perpetual-change.stats");
                cursor.require(
                    !stats.exclude_source_from_first_target,
                    "no source exclusion on a card subject",
                )?;
                let amount = |expression: &NumericExpression| {
                    lower_targetless_numeric_expression(expression, declarations)
                        .map_err(|error| cursor.fail(error.expectation()))
                };
                let power = amount(&stats.delta.power)?;
                let toughness = amount(&stats.delta.toughness)?;
                effects.push(json!({
                    "kind":"modifyPowerToughness", "object":object,
                    "power":power, "toughness":toughness, "duration":lifetime,
                }));
                effects.extend(
                    lower_keyword_grant_to_object(
                        &stats.keywords,
                        &stats.abilities,
                        &node.lifetime,
                        &object,
                        false,
                    )
                    .ok_or_else(|| cursor.fail("a keyword or rule a card keeps perpetually"))?,
                );
            }
            PerpetualCardChangeNode::Grant(grant) => {
                cursor.enter("lower.card-action.perpetual-change.grant");
                effects.extend(
                    lower_keyword_grant_to_object(
                        &grant.keywords,
                        &grant.abilities,
                        &node.lifetime,
                        &object,
                        false,
                    )
                    .ok_or_else(|| cursor.fail("a keyword or rule a card keeps perpetually"))?,
                );
            }
            PerpetualCardChangeNode::Characteristics(characteristics) => {
                cursor.enter("lower.card-action.perpetual-change.characteristics");
                let change = card_characteristic_change(&cursor, characteristics)?;
                cursor.require(
                    change.duration.as_ref() == Some(&EffectDurationNode::Perpetual),
                    "the card-identity lifetime of `perpetually`",
                )?;
                let binding = format!("{binding_id}:characteristics{index}");
                effects.extend(
                    lower_become_types_to_object(&change, &object, None, &binding)
                        .map_err(|expected| cursor.fail(expected))?,
                );
            }
            PerpetualCardChangeNode::Incorporate(cost) => {
                cursor.enter("lower.card-action.perpetual-change.incorporate");
                if let Err(error) = cost.fixed_runtime_mana_value() {
                    return Err(cursor.fail(error.expected()));
                }
                effects.push(json!({
                    "kind":"incorporateManaCost", "object":object,
                    "manaCost":cost.as_oracle_cost(), "duration":lifetime,
                }));
            }
        }
    }
    Ok(effects)
}
