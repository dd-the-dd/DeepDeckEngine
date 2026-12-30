use super::super::*;

/// Lower a shared object query once. Selection is a resolution decision and
/// does not add chooseTargets or any declaration-time target identity.
pub(in crate::oracle::canonical) fn lower_selected_permanents_effects(
    effect: &SelectedPermanentsEffectNode,
    declarations: TargetlessDeclarationSupport,
    scope: Option<&str>,
) -> Result<Vec<Value>, TargetlessLoweringError> {
    let mut effects = lower_selected_permanents_move(effect, declarations, scope)?;
    if effect.airbend {
        let binding = scope.map_or_else(
            || "airbendedCards".to_string(),
            |scope| format!("{scope}:airbendedCards"),
        );
        effects
            .last_mut()
            .filter(|_| effect.action == SelectedPermanentAction::Exile && effect.until.is_none())
            .ok_or(TargetlessLoweringError::UnsupportedEffect)?["bind"] = json!(binding);
        effects.extend(super::airbended_card_effects(&[
            json!({"kind":"boundObjects", "binding":binding}),
        ]));
    }
    Ok(effects)
}

fn lower_selected_permanents_move(
    effect: &SelectedPermanentsEffectNode,
    declarations: TargetlessDeclarationSupport,
    scope: Option<&str>,
) -> Result<Vec<Value>, TargetlessLoweringError> {
    let operand = &effect.operand;
    // A chosen operand ranked within its own candidates (`the creature with
    // the least power`) is the choice's extremum, not a candidate filter.
    let ranked = operand
        .bounds
        .as_ref()
        .and_then(|_| split_selection_extremum(&operand.query));
    let query = ranked.as_ref().map_or(&operand.query, |(query, _)| query);
    let (predicate, controller_filter) = lower_permanent_query_in_context(query, declarations)?;
    let Some(bounds) = &operand.bounds else {
        // `all|each QUERY`: every matching permanent on resolution, no
        // decision. The collection reads a controller population
        // (`your opponents control`) and the `other` source exclusion.
        let mut objects = json!({"kind":"eachPermanent", "where":predicate});
        match controller_filter {
            Some(LoweredQueryController::Player(player))
            | Some(LoweredQueryController::Population(player)) => objects["player"] = player,
            None => {}
        }
        if operand.query.exclude_source {
            objects["excludeSource"] = json!(true);
        }
        if effect.action == SelectedPermanentAction::ShuffleIntoOwnerLibrary {
            return Ok(shuffle_into_owner_libraries(objects, scope));
        }
        if let SelectedPermanentAction::PutOnOwnerLibrary { bottom } = effect.action {
            return Ok(vec![put_on_owner_libraries(objects, bottom)]);
        }
        return Ok(vec![match effect.action {
            SelectedPermanentAction::Untap => json!({"kind":"untapPermanents", "objects":objects}),
            // `tap all QUERY`: the established collection tap (CR 611.2c).
            SelectedPermanentAction::Tap => json!({"kind":"tapPermanent", "permanent":objects}),
            SelectedPermanentAction::ReturnToOwnerHand => {
                json!({"kind":"returnToOwnersHand", "object":objects})
            }
            // The shared permanent exile writer evaluates the collection on
            // resolution (CR 608.2c), like `destroy all`. `until SOURCE
            // leaves the battlefield` links each exiled object to the source
            // (CR 610.3).
            SelectedPermanentAction::Exile => {
                let mut exile = json!({"kind":"exilePermanent", "permanent":objects});
                if let Some(until) = effect.until {
                    exile["until"] = lower_zone_change_until(until);
                }
                exile
            }
            SelectedPermanentAction::Destroy { cannot_regenerate } => {
                lower_destroy_selected(objects, cannot_regenerate)
            }
            SelectedPermanentAction::ShuffleIntoOwnerLibrary
            | SelectedPermanentAction::PutOnOwnerLibrary { .. } => {
                unreachable!("library moves are lowered before the single-instruction actions")
            }
        }]);
    };
    let minimum = lower_targetless_numeric_expression(&bounds.minimum, declarations)?;
    let maximum = match &bounds.maximum {
        TargetCountBound::Amount(amount) => {
            lower_targetless_numeric_expression(amount, declarations)?
        }
        // `any number of` / `one or more` (no upper bound): every permanent
        // on the battlefield bounds the choice from above, a superset of
        // the candidates that never limits it below what is allowed; the
        // runtime clamps it to the candidates (the same population bound as
        // an unbounded target declaration).
        TargetCountBound::Unbounded => json!({"kind":"countPermanents", "allPlayers":true}),
    };
    let id = scope.map_or_else(
        || "selectedPermanents".to_string(),
        |scope| format!("{scope}:selectedPermanents"),
    );
    let mut candidates = json!({"kind":"permanents", "where":predicate});
    match controller_filter {
        Some(LoweredQueryController::Player(controller)) => candidates["controller"] = controller,
        // A choice's candidates name one controller; a population of
        // controllers has no candidate writer yet and is refused.
        Some(LoweredQueryController::Population(_)) => {
            return Err(TargetlessLoweringError::UnsupportedCollectionController);
        }
        None => {}
    }
    // `another creature you control` (CR 109.5 source exclusion).
    if operand.query.exclude_source {
        candidates["excludeSource"] = json!(true);
    }
    if let Some((_, extremum)) = &ranked {
        candidates["extremum"] = extremum.clone();
    }
    let choice = json!({"kind":"choosePermanents", "id":id, "player":controller(),
        "candidates":candidates, "minimum":minimum, "maximum":maximum});
    if effect.action == SelectedPermanentAction::ShuffleIntoOwnerLibrary {
        let mut effects = vec![choice];
        effects.extend(shuffle_into_owner_libraries(decision_result(&id), scope));
        return Ok(effects);
    }
    Ok(vec![
        choice,
        match effect.action {
            SelectedPermanentAction::Untap => {
                json!({"kind":"untapPermanents", "objects":decision_result(&id)})
            }
            // The chosen set is tapped; the tap action records the permanents
            // it actually tapped when a later `tapped this way` reads them.
            SelectedPermanentAction::Tap => {
                json!({"kind":"tapPermanent", "permanent":decision_result(&id)})
            }
            SelectedPermanentAction::ReturnToOwnerHand => {
                json!({"kind":"returnToOwnersHand", "object":decision_result(&id)})
            }
            // `until SOURCE leaves the battlefield` (CR 610.3): the shared
            // permanent exile writer links each chosen permanent it exiled
            // to the source, which returns them when it leaves.
            SelectedPermanentAction::Exile if effect.until.is_some() => {
                json!({"kind":"exilePermanent", "permanent":decision_result(&id),
                    "until":effect.until.map(lower_zone_change_until)})
            }
            // A chosen set is an object collection: the card mover exiles
            // every chosen permanent, each in its owner's exile.
            SelectedPermanentAction::Exile => json!({
                "kind":"moveCards",
                "cards":decision_result(&id),
                "to":{"kind":"exile",
                    "player":{"kind":"ownerOf","object":{"kind":"candidate"}},
                    "faceDown":false},
            }),
            // The shared destruction writer destroys every chosen
            // permanent (CR 701.8), honoring `can't be regenerated`.
            SelectedPermanentAction::Destroy { cannot_regenerate } => {
                lower_destroy_selected(decision_result(&id), cannot_regenerate)
            }
            SelectedPermanentAction::PutOnOwnerLibrary { bottom } => {
                put_on_owner_libraries(decision_result(&id), bottom)
            }
            SelectedPermanentAction::ShuffleIntoOwnerLibrary => {
                unreachable!("the shuffle is lowered before the single-instruction actions")
            }
        },
    ])
}

/// `put all QUERY on the bottom of their owners' libraries` (CR 400.3): the
/// shared card mover puts every selected permanent at one end of its owner's
/// library; each owner arranges the cards their library receives, unseen by
/// the other players (CR 401.4).
fn put_on_owner_libraries(objects: Value, bottom: bool) -> Value {
    json!({
        "kind":"moveCards",
        "cards":objects,
        "to":{"kind":"library",
            "player":{"kind":"ownerOf","object":{"kind":"candidate"}},
            "position": if bottom { "bottom" } else { "top" }},
        "order":{"kind":"ownerArranges"},
    })
}

/// `destroy OBJECTS [. It can't be regenerated]` over selected permanents.
fn lower_destroy_selected(objects: Value, cannot_regenerate: bool) -> Value {
    let mut destroy = json!({"kind":"destroyPermanent", "permanent":objects});
    if cannot_regenerate {
        destroy["cannotRegenerate"] = json!(true);
    }
    destroy
}

/// `shuffle all|each QUERY into their owners' libraries` (CR 701.24b): the
/// shared card mover puts every selected permanent into its owner's library
/// (CR 400.3) in a random order, then each library that received one of them
/// is shuffled once, whoever owns it.
fn shuffle_into_owner_libraries(objects: Value, scope: Option<&str>) -> Vec<Value> {
    let id = scope.map_or_else(
        || "shuffledPermanents".to_string(),
        |scope| format!("{scope}:shuffledPermanents"),
    );
    vec![
        json!({
            "kind":"moveCards",
            "cards":objects,
            "to":{"kind":"library",
                "player":{"kind":"ownerOf","object":{"kind":"candidate"}},
                "position":"bottom"},
            "order":{"kind":"random"},
            "bind":id,
        }),
        super::lower_shuffle_libraries_holding(json!({"kind":"boundObjects", "binding":id})),
    ]
}
