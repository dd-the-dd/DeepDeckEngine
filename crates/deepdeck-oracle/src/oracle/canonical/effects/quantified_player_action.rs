use super::super::*;

/// Player iteration owns the transient player identity. Action children stay
/// ordinary gainLife/loseLife/discardCards/drawCards primitives; explicit
/// controller actions following this node remain outside the iteration.
///
/// Atomic form: exactly one iteration or batch effect. Procedures (sacrifice)
/// and coordinated action lists lower through `lower_quantified_player_actions`.
pub(in crate::oracle::canonical) fn lower_quantified_player_action(
    node: &QuantifiedPlayerActionNode,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    let mut effects = lower_quantified_player_actions(node, declarations, None)?;
    if effects.len() != 1 {
        return Err(TargetlessLoweringError::UnsupportedEffect);
    }
    Ok(effects.remove(0))
}

/// CR 608.2c: instructions are followed in the order written, and CR 101.4
/// makes the population choose in APNAP order within one instruction. Each
/// action of the shared subject is therefore its own loop or batch that
/// finishes for every player before the next action starts; the engine's
/// iteration is never asked to interleave actions per player. `scope`
/// keeps the transient ids of sibling actions apart.
pub(in crate::oracle::canonical) fn lower_quantified_player_actions(
    node: &QuantifiedPlayerActionNode,
    declarations: TargetlessDeclarationSupport,
    scope: Option<&str>,
) -> Result<Vec<Value>, TargetlessLoweringError> {
    let mut lowered = Vec::new();
    for (ordinal, action) in node.actions.iter().enumerate() {
        // The first action keeps the caller's scope so single-action IR is
        // unchanged; later actions get a distinct one.
        let action_scope = if ordinal == 0 {
            scope.map(str::to_string)
        } else {
            Some(format!("{}:a{ordinal}", scope.unwrap_or("quantified")))
        };
        lowered.push(lower_quantified_action(
            node,
            action,
            declarations,
            action_scope.as_deref(),
            ordinal,
        )?);
    }
    // A later action restating each member's preceding result (`then draws
    // that many cards`) reads it through a per-member record.
    super::action_result_lowering::bind_member_step_quantities(&mut lowered, scope)
        .map_err(|_| TargetlessLoweringError::UnsupportedEffect)?;
    Ok(lowered.into_iter().flatten().collect())
}

fn lower_quantified_action(
    node: &QuantifiedPlayerActionNode,
    action: &QuantifiedPlayerAction,
    declarations: TargetlessDeclarationSupport,
    scope: Option<&str>,
    ordinal: usize,
) -> Result<Vec<Value>, TargetlessLoweringError> {
    let players = lower_quantified_population(node);
    // A vote is one procedure of the whole population (CR 701.38a).
    if let QuantifiedPlayerAction::Vote(vote) = action {
        return Ok(vec![super::lower_vote(vote, players)]);
    }
    // A sacrifice is a procedure (per-player choice, then one batch).
    if let QuantifiedPlayerAction::Sacrifice(sacrifice) = action {
        return lower_quantified_sacrifice(&players, sacrifice, declarations, scope);
    }
    // A loss action applies to the player set simultaneously; ordinary
    // forEachPlayer remains a sequential program, never an implicit batch.
    if let QuantifiedPlayerAction::Life(life) = action
        && life.action == TargetPlayerLifeAction::Lose
    {
        return Ok(vec![json!({
            "kind":"loseLife", "player":players,
            "amount":lower_targetless_numeric_expression(&life.amount, declarations)?,
        })]);
    }
    let player = json!({"kind":"boundValue", "id":"quantifiedPlayer"});
    let effects = lower_quantified_member_action(action, player, declarations, ordinal)?;
    Ok(vec![
        json!({"kind":"forEachPlayer", "players":players, "bind":"quantifiedPlayer", "effects":effects}),
    ])
}

/// The action one member of a quantified population performs, with
/// `player` naming that member (`each opponent discards a card unless they
/// pay {1}`: the member who did not pay). A sacrifice is a procedure of its
/// own (`lower_player_sacrifice_effects`) and is refused here.
pub(in crate::oracle::canonical) fn lower_quantified_member_action(
    action: &QuantifiedPlayerAction,
    player: Value,
    declarations: TargetlessDeclarationSupport,
    ordinal: usize,
) -> Result<Vec<Value>, TargetlessLoweringError> {
    Ok(match action {
        QuantifiedPlayerAction::Life(life) => vec![json!({
            "kind":match life.action {
                TargetPlayerLifeAction::Gain => "gainLife",
                TargetPlayerLifeAction::Lose => "loseLife",
            }, "player":player,
            "amount":lower_targetless_numeric_expression(&life.amount, declarations)?,
        })],
        QuantifiedPlayerAction::Draw(count) => vec![json!({
            "kind":"drawCards", "player":player,
            "count":lower_targetless_numeric_expression(count, declarations)?,
        })],
        QuantifiedPlayerAction::Mill(count) => vec![json!({
            "kind":"mill", "player":player,
            "count":lower_targetless_numeric_expression(count, declarations)?,
        })],
        // CR 122.1: counters on each player of the population.
        QuantifiedPlayerAction::Counters(node) => vec![json!({
            "kind":"addPlayerCounters", "player":player,
            "counter":node.counter.as_str(),
            "count":lower_targetless_numeric_expression(&node.count, declarations)?,
        })],
        QuantifiedPlayerAction::Hand(PlayerHandVerb::Discard) => {
            vec![json!({"kind":"discardHand", "player":player})]
        }
        QuantifiedPlayerAction::Hand(PlayerHandVerb::Reveal) => vec![json!({
            "kind":"revealHand", "player":player,
            "duration":{"kind":"untilEndOfCurrentTurn"},
        })],
        // CR 702.11d, 702.18d: the member's own keyword grant.
        QuantifiedPlayerAction::Status(status) => lower_player_status_action(status, player)
            .map_err(|_| TargetlessLoweringError::UnsupportedEffect)?,
        // Both are procedures of the whole population, never one member's.
        QuantifiedPlayerAction::Sacrifice(_) | QuantifiedPlayerAction::Vote(_) => {
            return Err(TargetlessLoweringError::UnsupportedEffect);
        }
        QuantifiedPlayerAction::Discard(discard) => {
            // Validate declaration availability/bounds before delegating to
            // the existing discard child and its independent random selector.
            if let Some(count) = discard.quantity.count() {
                validate_targetless_numeric_expression(count, declarations)?;
            }
            let random_selection = if ordinal == 0 {
                "quantifiedDiscard".to_string()
            } else {
                format!("quantifiedDiscard{ordinal}")
            };
            lower_player_discard_action_for_player(
                discard,
                PlayerDiscardLoweringIds {
                    target_player: "unusedQuantifiedTarget",
                    random_selection: &random_selection,
                },
                player,
            )
            .map_err(|_| TargetlessLoweringError::UnsupportedEffect)?
        }
    })
}

/// `each other player` is every player except the ability controller, which is
/// exactly the controller's opponents in the engine's player model.
pub(in crate::oracle::canonical) fn lower_quantified_population(
    node: &QuantifiedPlayerActionNode,
) -> Value {
    if node.excluding_controller {
        lower_player_set_reference(PlayerSetReferenceNode::OpponentsOfAbilityController)
    } else {
        lower_player_set_reference(node.players)
    }
}

/// CR 101.4: every player of the population chooses in APNAP order (the
/// per-player iteration), then all chosen permanents are sacrificed as one
/// simultaneous batch. Choice and performance are independent primitives; the
/// batch only receives the collected selections, never a recomputed candidate
/// set. `scope` keeps the transient ids of sibling actions apart.
fn lower_quantified_sacrifice(
    players: &Value,
    action: &PlayerSacrificeActionNode,
    declarations: TargetlessDeclarationSupport,
    scope: Option<&str>,
) -> Result<Vec<Value>, TargetlessLoweringError> {
    // `each player sacrifices all QUERY they control` (CR 701.21a): every
    // member's matching permanents in one simultaneous batch, no choice.
    if action.selection == PlayerSacrificeSelection::Every {
        return Ok(vec![lower_every_sacrifice(
            players.clone(),
            &action.object,
            declarations,
        )?]);
    }
    let id = |name: &str| match scope {
        Some(scope) => format!("{scope}:{name}"),
        None => name.to_string(),
    };
    let player_binding = id("quantifiedPlayer");
    let decision = id("quantifiedSacrifice");
    let collection = id("quantifiedSacrificed");
    let player = json!({"kind":"boundValue", "id":player_binding});
    let choice = lower_player_sacrifice_choice(action, player, &decision, declarations)?;
    Ok(vec![
        json!({
            "kind":"forEachPlayer", "players":players.clone(), "bind":player_binding,
            "effects":[choice],
            "collect":{
                "bind":collection,
                "objects":{"kind":"decisionResult", "decisionId":decision},
            },
        }),
        json!({
            "kind":"sacrificePermanents", "player":players.clone(),
            "objects":{"kind":"boundObjects", "binding":collection},
        }),
    ])
}

#[cfg(test)]
#[path = "quantified_player_action_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "quantified_sacrifice_tests.rs"]
mod sacrifice_tests;
