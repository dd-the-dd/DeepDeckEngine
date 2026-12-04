//! Token creations performed by the controller of an earlier declared
//! target (`Destroy target creature. Its controller creates a 2/4 white Ox
//! creature token.`, CR 109.4, 111.2).
//!
//! The performer is the shared object-player relation over the target slot
//! the binding environment resolved for `its`: `controllerOf` the declared
//! target, which the runtime reads from the departed target's last known
//! information once an earlier action moved it (CR 608.2h). The token
//! descriptions, quantities and created-token binding are the shared
//! creation primitives; this parent only supplies their player. The
//! historical creature-only node and the explicit description node are the
//! two parsed forms of the same creation and lower to the same primitive.
use super::*;

/// The `controllerOf` reading of `its controller` over an earlier declared
/// permanent target of the sequence.
fn target_controller(
    cursor: &mut OracleTokenCursor<'_>,
    player: LocalPlayerReference,
    target_bindings: &[(TargetBinding, String)],
) -> Result<Value, EffectSequenceLoweringFailure> {
    cursor.enter("lower.create-tokens.target-controller");
    let LocalPlayerReference::ControllerOf(binding) = player else {
        return Err(EffectSequenceLoweringFailure::FailedInvariant(
            cursor.fail("the controller of an earlier declared target"),
        ));
    };
    let target_id = target_bindings
        .iter()
        .find_map(|(candidate, target_id)| (*candidate == binding).then_some(target_id))
        .ok_or_else(|| {
            cursor.fail("an earlier permanent target for the token-controller anaphor")
        })?;
    Ok(json!({"kind": "controllerOf", "object": chosen_target(target_id)}))
}

fn declarations(context: EffectSequenceLoweringContext) -> TargetlessDeclarationSupport {
    match context {
        EffectSequenceLoweringContext::NoExternalX => TargetlessDeclarationSupport::None,
        EffectSequenceLoweringContext::ValidateXAfterCardComposition => {
            TargetlessDeclarationSupport::XValue
        }
    }
}

/// Binds the created set when the next action names the created tokens;
/// several written bodies are one created set (CR 111.1).
fn bind_created_set(sequence: &EffectSequenceNode, effect_index: usize, creations: &mut [Value]) {
    if created_tokens_are_next_antecedent(sequence, effect_index)
        && creations
            .iter()
            .all(|creation| creation["kind"] == "createTokens")
    {
        for (index, creation) in creations.iter_mut().enumerate() {
            creation["bind"] = json!(CREATED_TOKENS_BINDING);
            if index > 0 {
                creation["bindJoin"] = json!(true);
            }
        }
    }
}

/// A written or predefined description (`a 3/3 colorless Golem artifact
/// creature token`) created by the controller of an earlier target.
pub(super) fn lower_controller_of_target_token_creations(
    cursor: &mut OracleTokenCursor<'_>,
    node: &ExplicitTokenCreationNode,
    sequence: &EffectSequenceNode,
    effect_index: usize,
    target_bindings: &[(TargetBinding, String)],
    context: EffectSequenceLoweringContext,
    effects: &mut Vec<Value>,
) -> Result<(), EffectSequenceLoweringFailure> {
    let player = target_controller(cursor, node.player, target_bindings)?;
    let declarations = declarations(context);
    let mut creations = Vec::new();
    for body in std::iter::once(&node.body).chain(node.additional.iter()) {
        cursor.enter("lower.create-tokens.target-controller.body");
        cursor.require(
            body.object_operand().is_none(),
            "a written or predefined token description without an object operand",
        )?;
        if let TokenSpecNode::Described(template) = &body.spec
            && let Some(statistics) = &template.statistics
        {
            // `X/X`: the statistics need the declaration a quantity X needs.
            for amount in [&statistics.power, &statistics.toughness] {
                validate_targetless_numeric_expression(amount, declarations).map_err(|error| {
                    EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                        cursor.fail(error.expectation()),
                    )
                })?;
            }
        }
        let quantity = lower_sequence_bound_amount(
            cursor,
            &body.quantity,
            sequence,
            target_bindings,
            context,
        )?;
        let creation = lower_token_creation_body(body, player.clone(), quantity)
            .map_err(|expected| cursor.fail(expected))?;
        creations.push(creation);
    }
    bind_created_set(sequence, effect_index, &mut creations);
    effects.extend(creations);
    Ok(())
}

/// The historical creature-only description (`a 2/4 white Ox creature
/// token`) created by the controller of an earlier target.
pub(super) fn lower_controller_of_target_creature_tokens(
    cursor: &mut OracleTokenCursor<'_>,
    node: &CreateTokensEffectNode,
    sequence: &EffectSequenceNode,
    effect_index: usize,
    target_bindings: &[(TargetBinding, String)],
    context: EffectSequenceLoweringContext,
    effects: &mut Vec<Value>,
) -> Result<(), EffectSequenceLoweringFailure> {
    let player = target_controller(cursor, node.player, target_bindings)?;
    cursor.enter("lower.create-tokens.target-controller.quantity");
    if node.quantity == NumericAtom::VariableX
        && declarations(context) != TargetlessDeclarationSupport::XValue
    {
        return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
            cursor.fail(TargetlessLoweringError::RequiresDeclaration.expectation()),
        ));
    }
    let mut creations = vec![json!({
        "kind": "createTokens",
        "controller": player,
        "quantity": lower_numeric_atom(node.quantity),
        "token": {
            "colors": node
                .token
                .colors
                .iter()
                .map(|color| canonical_color_name(*color))
                .collect::<Vec<_>>(),
            "types": ["Creature"],
            "subtypes": node
                .token
                .subtypes
                .iter()
                .map(|subtype| subtype.ir_name())
                .collect::<Vec<_>>(),
            "power": node.token.power,
            "toughness": node.token.toughness,
            "abilities": [],
        },
    })];
    bind_created_set(sequence, effect_index, &mut creations);
    effects.extend(creations);
    Ok(())
}
