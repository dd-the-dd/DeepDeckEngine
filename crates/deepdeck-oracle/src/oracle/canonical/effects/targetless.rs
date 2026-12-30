use super::super::*;

/// Describes which declaration-backed values are already available to a
/// caller lowering an otherwise targetless local effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TargetlessDeclarationSupport {
    None,
    XValue,
}

/// A targetless effect can be structurally recognized but still be illegal in
/// a parent that cannot collect a target or declaration. Keeping those cases
/// distinct lets the parent emit a committed machine diagnostic instead of
/// silently dropping or approximating the effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TargetlessLoweringError {
    RequiresTarget,
    RequiresDeclaration,
    UnsupportedEffect,
    RuntimeIntegerRange,
    RuntimeArithmeticRange,
    InvalidNumericArithmetic,
    UnsupportedPermissionAmount,
    UnsupportedPermissionLifetime,
    UnsupportedCollectionController,
    UnsupportedCollectionPredicate,
}

impl TargetlessLoweringError {
    pub(in crate::oracle::canonical) fn expectation(self) -> &'static str {
        match self {
            Self::RequiresTarget => "a targetless effect requiring no target declaration",
            Self::RequiresDeclaration => {
                "a targetless effect requiring no unavailable value declaration"
            }
            Self::UnsupportedEffect => "a supported atomic targetless effect",
            Self::RuntimeIntegerRange => "a runtime numeric literal representable as i32",
            Self::RuntimeArithmeticRange => {
                "constant arithmetic with every intermediate result representable as i32"
            }
            Self::InvalidNumericArithmetic => "a nonzero constant divisor for numeric arithmetic",
            Self::UnsupportedPermissionAmount => "a positive i32 literal additional-land allowance",
            Self::UnsupportedPermissionLifetime => {
                "a temporary land allowance ending with the current turn"
            }
            Self::UnsupportedCollectionController => {
                "a permanent collection with one fixed controller or no player restriction"
            }
            Self::UnsupportedCollectionPredicate => {
                "a permanent collection predicate executable without declaration-dependent filtering"
            }
        }
    }
}

fn lower_atom(
    atom: &NumericAtom,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    if let NumericAtom::Integer(value) = atom
        && i32::try_from(*value).is_err()
    {
        return Err(TargetlessLoweringError::RuntimeIntegerRange);
    }
    if atom == &NumericAtom::VariableX && declarations != TargetlessDeclarationSupport::XValue {
        return Err(TargetlessLoweringError::RequiresDeclaration);
    }
    Ok(lower_numeric_atom(atom.clone()))
}

#[path = "targetless_numeric_validation.rs"]
mod numeric_validation;
pub(in crate::oracle::canonical) use numeric_validation::validate as validate_targetless_numeric_expression;

pub(in crate::oracle::canonical) fn lower_targetless_numeric_expression(
    expression: &NumericExpression,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    validate_targetless_numeric_expression(expression, declarations)?;
    match expression {
        NumericExpression::Atom(atom) => lower_atom(atom, declarations),
        NumericExpression::PowerOf(_)
        | NumericExpression::ManaValueOf(_)
        | NumericExpression::QualifiedTargetProperty { .. }
        | NumericExpression::CountersOnRecipient { .. } => {
            Err(TargetlessLoweringError::RequiresTarget)
        }
        NumericExpression::ObjectProperty { .. }
        | NumericExpression::CountQuery(_)
        | NumericExpression::CountCounters { .. }
        | NumericExpression::PermanentCount(_)
        | NumericExpression::SourceCastX
        | NumericExpression::ColorsOfManaSpentToCastSource
        | NumericExpression::EventValue(_)
        | NumericExpression::CountDistinctCardTypes { .. }
        | NumericExpression::OpponentCount(_)
        | NumericExpression::EventHistoryCount(_)
        | NumericExpression::Devotion(_)
        | NumericExpression::ActionResultQuantity { .. }
        | NumericExpression::Add { .. }
        | NumericExpression::Subtract { .. }
        | NumericExpression::Multiply { .. }
        | NumericExpression::PlayerFact { .. }
        | NumericExpression::SacrificedCostObjectProperty(_)
        | NumericExpression::BoundObjectProperty { .. }
        | NumericExpression::Quantity(_)
        | NumericExpression::GreatestPropertyAmong { .. }
        | NumericExpression::CardsInZone { .. }
        | NumericExpression::ActionResultCount { .. }
        | NumericExpression::Divide { .. } => {
            lower_numeric_expression(expression).ok_or(TargetlessLoweringError::UnsupportedEffect)
        }
    }
}

/// A player without a declaration of this action: the controller, or a
/// player the binding environment names without a target slot (the event's
/// player, the controller of an event object).
fn targetless_player(player: LocalPlayerReference) -> Result<Value, TargetlessLoweringError> {
    match player {
        LocalPlayerReference::Controller => Ok(controller()),
        LocalPlayerReference::Bound(reference) => bound_player_reference_value(reference, &[], &[])
            .ok_or(TargetlessLoweringError::RequiresTarget),
        LocalPlayerReference::ControllerOf(_) | LocalPlayerReference::ControllerOfQualified(_) => {
            Err(TargetlessLoweringError::RequiresTarget)
        }
    }
}

/// One fixed recipient group of a damage frame. A permanent collection is the
/// shared object query (`eachPermanent`), evaluated when the damage resolves.
pub(in crate::oracle::canonical) fn lower_targetless_damage_recipient(
    recipient: &DamageRecipientNode,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    match recipient {
        DamageRecipientNode::Player(LocalPlayerReference::Controller) => Ok(controller()),
        DamageRecipientNode::PlayerSet(players) => Ok(lower_player_set_reference(*players)),
        // CR 102.3: `each other player` is every player but the controller;
        // a relative predicate filters the members when the damage resolves.
        DamageRecipientNode::Population(query) => {
            if query.excluding_controller
                && query.except.is_none()
                && query.predicate.is_none()
                && query.players == PlayerSetReferenceNode::EachPlayer
            {
                Ok(json!({"kind": "playersExcept", "player": controller()}))
            } else if !query.excluding_controller
                && query.except.is_none()
                && query.predicate.is_none()
                && !query.unique
            {
                // An unrestricted population (`each other player` after an
                // event that records one player) is its own player set.
                Ok(lower_player_set_reference(query.players))
            } else {
                lower_player_population_query(query, None)
                    .map_err(|_| TargetlessLoweringError::UnsupportedEffect)
            }
        }
        DamageRecipientNode::Targets(_)
        | DamageRecipientNode::Divided(_)
        | DamageRecipientNode::Player(
            LocalPlayerReference::ControllerOf(_) | LocalPlayerReference::ControllerOfQualified(_),
        ) => Err(TargetlessLoweringError::RequiresTarget),
        DamageRecipientNode::Player(player @ LocalPlayerReference::Bound(_)) => {
            targetless_player(*player)
        }
        DamageRecipientNode::EachPermanent(collection) => {
            if object_predicate_uses_x(&collection.objects.predicate)
                && declarations != TargetlessDeclarationSupport::XValue
            {
                return Err(TargetlessLoweringError::RequiresDeclaration);
            }
            let mut objects = json!({
                "kind": "eachPermanent",
                "where": lower_permanent_object_predicate(&collection.objects.predicate),
            });
            if let Some(scope) = collection.objects.controller {
                objects["player"] = lower_object_controller_scope(scope);
            }
            if collection.exclude_source {
                objects["excludeSource"] = json!(true);
            }
            Ok(objects)
        }
        // A conjunction expands into one atom per group in the plural lowerer.
        DamageRecipientNode::All(_) => Err(TargetlessLoweringError::UnsupportedEffect),
        // Without the program's target bindings only references to the
        // event, the source or its attachment have a value.
        DamageRecipientNode::BoundPlayer(reference) => {
            bound_player_reference_value(*reference, &[], &[])
                .ok_or(TargetlessLoweringError::RequiresTarget)
        }
        DamageRecipientNode::BoundObject(reference) => {
            bound_permanent_reference_value(*reference, &[])
                .ok_or(TargetlessLoweringError::RequiresTarget)
        }
        DamageRecipientNode::AttackedRecipient(attacker) => {
            lower_attacked_recipient(*attacker, &[])
        }
    }
}

/// `the player or planeswalker ATTACKER is attacking` (CR 506.3): resolved
/// from the combat at resolution, through the attacker's reference.
pub(in crate::oracle::canonical) fn lower_attacked_recipient(
    attacker: PermanentEffectReference,
    bindings: &[(TargetBinding, String)],
) -> Result<Value, TargetlessLoweringError> {
    let object = bound_permanent_reference_value(attacker, bindings)
        .ok_or(TargetlessLoweringError::RequiresTarget)?;
    Ok(json!({ "kind": "attackedRecipientOf", "object": object }))
}

/// Expands procedural actions and retains atomic effects as one-element lists.
/// The caller's scope isolates transient bindings between sibling actions.
pub(in crate::oracle::canonical) fn lower_targetless_local_effects(
    effect: &LocalEffectNode,
    declarations: TargetlessDeclarationSupport,
    scope: Option<&str>,
) -> Result<Vec<Value>, TargetlessLoweringError> {
    if let LocalEffectNode::CreateExplicitTokens(node) = effect {
        return lower_explicit_token_creations(node, declarations);
    }
    // `to each creature and each player`: the same source and amount reach
    // every recipient group; each group is one shared damage atom.
    if let LocalEffectNode::DealDamage(damage) = effect
        && let DamageRecipientNode::All(groups) = &damage.recipient
    {
        return groups
            .iter()
            .map(|group| {
                lower_targetless_local_effect(
                    &LocalEffectNode::DealDamage(DamageEffectNode {
                        source: damage.source.clone(),
                        amount: damage.amount.clone(),
                        recipient: group.clone(),
                        unpreventable: damage.unpreventable,
                        excess_to_recipient_controller: damage.excess_to_recipient_controller,
                    }),
                    declarations,
                )
            })
            .collect();
    }
    if let LocalEffectNode::DiscardCards(action) = effect {
        if action.player != PlayerEffectSubject::Controller {
            return Err(TargetlessLoweringError::RequiresTarget);
        }
        // Contextual numeric validation precedes the shared discard lowering;
        // a variable use cannot manufacture its own producer.
        if let Some(count) = action.quantity.count() {
            validate_targetless_numeric_expression(count, declarations)?;
        }
        let random_selection = scope.map_or_else(
            || "discardSelection".to_string(),
            |scope| format!("{scope}:discardSelection"),
        );
        return lower_player_discard_action_for_player(
            action,
            PlayerDiscardLoweringIds {
                target_player: "unusedControllerDiscardTarget",
                random_selection: &random_selection,
            },
            controller(),
        )
        .map_err(|_| TargetlessLoweringError::UnsupportedEffect);
    }
    if let LocalEffectNode::QuantifiedPlayerAction(node) = effect {
        return lower_quantified_player_actions(node, declarations, scope);
    }
    if let LocalEffectNode::SelectedPermanents(untap) = effect {
        return lower_selected_permanents_effects(untap, declarations, scope);
    }
    if let LocalEffectNode::Amass(amass) = effect {
        return lower_amass_effects(amass, declarations, scope);
    }
    if let LocalEffectNode::EmpowerJace(empower) = effect {
        return lower_empower_jace_effects(empower, declarations, scope);
    }
    if let LocalEffectNode::Investigate(investigate) = effect {
        return lower_investigate(investigate)
            .map(|effect| vec![effect])
            .ok_or(TargetlessLoweringError::RequiresTarget);
    }
    if let LocalEffectNode::PermanentKeywordAction(keyword_action) = effect {
        let quantity = keyword_action
            .quantity
            .as_ref()
            .map(|quantity| lower_targetless_numeric_expression(quantity, declarations))
            .transpose()?;
        let object = lower_nontargeted_permanent_operand(&keyword_action.targets)?;
        let scope = scope.map_or_else(
            || keyword_action.action.name().to_string(),
            |scope| format!("{scope}:{}", keyword_action.action.name()),
        );
        return lower_permanent_keyword_action(keyword_action.action, object, quantity, &scope)
            .map_err(|_| TargetlessLoweringError::UnsupportedEffect);
    }
    if let LocalEffectNode::ControllerKeywordAction(keyword_action) = effect {
        let quantity = keyword_action
            .quantity
            .as_ref()
            .map(|quantity| lower_targetless_numeric_expression(quantity, declarations))
            .transpose()?;
        let times = keyword_action
            .times
            .as_ref()
            .map(|times| lower_targetless_numeric_expression(times, declarations))
            .transpose()?;
        let scope = scope.unwrap_or("controllerKeywordAction");
        return lower_controller_keyword_action(keyword_action.action, quantity, scope)
            .map(|effects| repeat_keyword_action(effects, times))
            .map_err(|_| TargetlessLoweringError::UnsupportedEffect);
    }
    let partition = match effect {
        LocalEffectNode::Scry(node) => {
            Some((LibraryPartitionAction::Scry, &node.player, &node.count))
        }
        LocalEffectNode::Surveil(node) => {
            Some((LibraryPartitionAction::Surveil, &node.player, &node.count))
        }
        _ => None,
    };
    if let Some((action, recipient, quantity)) = partition {
        let player = targetless_player(*recipient)?;
        let count = lower_targetless_numeric_expression(quantity, declarations)?;
        return lower_library_partition_effects_for_player(action, quantity, count, player, scope)
            .map_err(|_| TargetlessLoweringError::UnsupportedEffect);
    }
    lower_targetless_local_effect(effect, declarations).map(|effect| vec![effect])
}

/// Lowers atomic local effects whose recipient is fixed by the ability's
/// controller. Target selection and declaration collection intentionally stay
/// outside this boundary.
pub(in crate::oracle::canonical) fn lower_targetless_local_effect(
    effect: &LocalEffectNode,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    match effect {
        // A move needs the program's result binding (CR 122.5).
        LocalEffectNode::CardAction(_)
        | LocalEffectNode::OptionalSequence(_)
        | LocalEffectNode::MoveCounters(_) => Err(TargetlessLoweringError::UnsupportedEffect),
        LocalEffectNode::QuantifiedPlayerAction(node) => {
            lower_quantified_player_action(node, declarations)
        }
        LocalEffectNode::AddMana(effect) => {
            lower_add_mana_effect_with(effect, &mut lower_numeric_expression)
                .ok_or(TargetlessLoweringError::RequiresTarget)
        }
        LocalEffectNode::TemporaryPlayerPermission(node) => lower_temporary_player_permission(node),
        LocalEffectNode::DealDamage(effect) => {
            let source = match effect.fixed_source() {
                Some(reference) => local_object_ref(reference),
                None => return Err(TargetlessLoweringError::RequiresTarget),
            };
            let recipient = lower_targetless_damage_recipient(&effect.recipient, declarations)?;
            let mut lowered = json!({
                "kind": "dealDamage",
                "source": source,
                "amount": lower_targetless_numeric_expression(&effect.amount, declarations)?,
                "recipient": recipient,
            });
            super::damage::mark_unpreventable_damage(effect, &mut lowered);
            Ok(lowered)
        }
        LocalEffectNode::GainLife(effect) => {
            let player = targetless_player(effect.player)?;
            Ok(json!({
                "kind": "gainLife",
                "player": player,
                "amount": lower_targetless_numeric_expression(&effect.amount, declarations)?,
            }))
        }
        LocalEffectNode::LoseLife(effect) => {
            let player = targetless_player(effect.player)?;
            Ok(json!({
                "kind": "loseLife",
                "player": player,
                "amount": lower_targetless_numeric_expression(&effect.amount, declarations)?,
            }))
        }
        LocalEffectNode::DrawCards(effect) => {
            let player = targetless_player(effect.player)?;
            Ok(json!({
                "kind": "drawCards",
                "player": player,
                "count": lower_targetless_numeric_expression(&effect.count, declarations)?,
            }))
        }
        LocalEffectNode::OptionalDrawCards(_) => Err(TargetlessLoweringError::RequiresDeclaration),
        LocalEffectNode::Amass(_) | LocalEffectNode::EmpowerJace(_) => {
            Err(TargetlessLoweringError::UnsupportedEffect)
        }
        LocalEffectNode::DiscardCards(_)
        | LocalEffectNode::SelectedPermanents(_)
        | LocalEffectNode::Scry(_)
        | LocalEffectNode::Surveil(_) => {
            // A library procedure is a vector of primitives. Scalar callers
            // must opt into the shared plural adapter rather than emit a
            // high-level engine operation or silently wrap a compound effect.
            Err(TargetlessLoweringError::UnsupportedEffect)
        }
        // The source or a collection; declared, bound and chosen operands
        // are lowered by the program (`effect_sequence.rs`).
        LocalEffectNode::TransformPermanent(effect) => Ok(json!({
            "kind": "transformPermanent",
            "object": lower_nontargeted_permanent_operand(&effect.permanent)?,
        })),
        // The untap window names the permanent's controller; the sequence
        // lowering owns its subject bindings.
        LocalEffectNode::UntapRestriction(_)
        | LocalEffectNode::RuleChange(_)
        | LocalEffectNode::Performed(_) => Err(TargetlessLoweringError::UnsupportedEffect),
        LocalEffectNode::TapPermanents(effect) => Ok(lower_tap_state_change(
            effect.untap,
            lower_nontargeted_permanent_operand(&effect.targets)?,
        )),
        LocalEffectNode::PreventDamage(effect) => {
            lower_targetless_prevent_damage(effect, declarations)
        }
        // A procedure is a vector of primitives; scalar callers use the
        // plural adapter above. A single designation stays scalar.
        LocalEffectNode::PermanentKeywordAction(effect) => {
            match lower_permanent_keyword_action(
                effect.action,
                lower_nontargeted_permanent_operand(&effect.targets)?,
                None,
                effect.action.name(),
            )
            .map_err(|_| TargetlessLoweringError::UnsupportedEffect)?
            .as_slice()
            {
                [single] if effect.quantity.is_none() => Ok(single.clone()),
                _ => Err(TargetlessLoweringError::UnsupportedEffect),
            }
        }
        LocalEffectNode::ControllerKeywordAction(_) => {
            Err(TargetlessLoweringError::UnsupportedEffect)
        }
        // Listed or chosen counter kinds are lowered by the effect sequence.
        LocalEffectNode::PutCounters(effect)
            if effect.direction == CounterChangeDirection::Divided
                || !effect.kinds.is_single()
                || effect.members.is_some() =>
        {
            Err(TargetlessLoweringError::UnsupportedEffect)
        }
        LocalEffectNode::PutCounters(effect)
            if effect.direction == CounterChangeDirection::Remove =>
        {
            lower_counter_removal(
                lower_nontargeted_permanent_operand(&effect.permanent)?,
                effect,
            )
            .ok_or(TargetlessLoweringError::UnsupportedEffect)
        }
        LocalEffectNode::PutCounters(effect) => Ok(json!({
            "kind": "putCounters",
            "permanent": lower_nontargeted_permanent_operand(&effect.permanent)?,
            "counter": effect.counter.as_str(),
            "count": lower_targetless_numeric_expression(&effect.count, declarations)?,
        })),
        // Zone collection recognition remains shared. Its old combined
        // transport is retired until the generic moveCards path is proved.
        LocalEffectNode::ZoneBatch(_) => Err(TargetlessLoweringError::UnsupportedEffect),
        LocalEffectNode::Sacrifice(effect) => lower_sacrifice_effect(effect, declarations),
        LocalEffectNode::DestroyCollection(effect) => {
            Ok(lower_destroy_permanent_collection_effect(effect))
        }
        LocalEffectNode::Retarget(_)
        | LocalEffectNode::ControlChange(_)
        | LocalEffectNode::CopyStackObject(_)
        | LocalEffectNode::AdditionalPhases(_)
        | LocalEffectNode::RepeatProcess(_)
        | LocalEffectNode::CastSpellEntryCounters(_)
        | LocalEffectNode::CounterSpell(_)
        | LocalEffectNode::TemporaryKeywordGrant(_)
        | LocalEffectNode::MillCards(_)
        | LocalEffectNode::ZoneChange(_)
        | LocalEffectNode::Airbend(_)
        | LocalEffectNode::TargetCardZoneChange(_)
        | LocalEffectNode::PlayerAction(_)
        | LocalEffectNode::TargetPlayerLife(_)
        | LocalEffectNode::ModifyStats(_)
        | LocalEffectNode::BecomeTypes(_)
        | LocalEffectNode::Attach(_)
        | LocalEffectNode::Choose(_)
        | LocalEffectNode::ReferencedPermanentAction(_)
        | LocalEffectNode::UntapTarget(_)
        | LocalEffectNode::Fight(_) => Err(TargetlessLoweringError::RequiresTarget),
        LocalEffectNode::MoveCards(_)
        | LocalEffectNode::CreateExplicitTokens(_)
        | LocalEffectNode::CreateTokens(_)
        | LocalEffectNode::CreateNamedTokens(_)
        | LocalEffectNode::OptionalLibrarySearch(_)
        | LocalEffectNode::ControllerLibrarySearch(_)
        | LocalEffectNode::Earthbend(_)
        | LocalEffectNode::OptionalCardDeployment(_) => {
            Err(TargetlessLoweringError::RequiresDeclaration)
        }
        // Only a source move with an explicitly proved origin is a standalone
        // primitive here; the other source moves need a caller-owned binding.
        LocalEffectNode::MoveSource(movement)
            if movement.source == LocalObjectReference::SourceSelf
                // An attachment needs the sequence's operand lowering.
                && movement.attached_to.is_none()
                && (movement.from == SourceZone::Graveyard
                    // `put this card from your hand onto the battlefield`:
                    // the ability is activated from hand, where the card is.
                    || (movement.from == SourceZone::Hand
                        && movement.to == SourceZone::Battlefield)
                    // `return SOURCE to its owner's hand` (CR 108.3).
                    || (movement.from == SourceZone::Battlefield
                        && movement.to == SourceZone::Hand
                        && movement.controller == SourceMoveController::Owner)) =>
        {
            Ok(lower_source_move_effect(movement, self_ref(), None))
        }
        // `Return Trusty Boomerang to its owner's hand` inside the quote the
        // Equipment grants: the granting permanent returns (CR 108.3,
        // 113.2c); the runtime finds it only while it is that object.
        LocalEffectNode::MoveSource(movement)
            if movement.source == LocalObjectReference::GrantingSource
                && movement.attached_to.is_none()
                && movement.from == SourceZone::Battlefield
                && movement.to == SourceZone::Hand
                && movement.controller == SourceMoveController::Owner =>
        {
            Ok(lower_source_move_effect(
                movement,
                local_object_ref(movement.source),
                None,
            ))
        }
        // CR 701.16a: one ordinary named-token creation.
        LocalEffectNode::Investigate(effect) => {
            lower_investigate(effect).ok_or(TargetlessLoweringError::RequiresTarget)
        }
        LocalEffectNode::MoveSource(_)
        | LocalEffectNode::MoveResultCard(_)
        | LocalEffectNode::LoseAbilities(_)
        | LocalEffectNode::DestroyReferencedSet(_) => {
            Err(TargetlessLoweringError::UnsupportedEffect)
        }
    }
}

#[cfg(test)]
#[path = "surveil_lowering_tests.rs"]
mod surveil_tests;

#[cfg(test)]
#[path = "targetless_numeric_context_tests.rs"]
mod numeric_context_tests;

/// CR 122.8: `remove N KIND counter(s) from OBJECT`, the runtime
/// `removeCounters` of the ability's own object with a literal count, and
/// `remove all KIND counters from OBJECT`, whose count is that object's own
/// count of the kind (any object the runtime resolves). Any other object or
/// count has no runtime and stays unsupported.
pub(in crate::oracle::canonical) fn lower_counter_removal(
    object: Value,
    effect: &PutCountersOnObjectEffectNode,
) -> Option<Value> {
    if let NumericExpression::CountersOnRecipient { counter } = &effect.count {
        return Some(json!({
            "kind": "removeCounters",
            "permanent": object.clone(),
            "counter": effect.counter.as_str(),
            "count": {
                "kind": "counterCountOf",
                "object": object,
                "counter": counter.as_str(),
            },
        }));
    }
    let NumericExpression::Atom(NumericAtom::Integer(count)) = effect.count else {
        return None;
    };
    (count > 0 && matches!(object["kind"].as_str(), Some("self" | "abilitySource"))).then(|| {
        json!({
            "kind": "removeCounters",
            "permanent": object,
            "counter": effect.counter.as_str(),
            "count": count,
        })
    })
}
