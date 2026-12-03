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
