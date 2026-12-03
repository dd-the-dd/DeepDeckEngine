//! Lowers `prevent AMOUNT [combat] damage ...` (CR 615) to the engine's
//! `preventDamage` shield. The shield names an amount (`all` or a numeric
//! expression), an optional recipient, an optional source and the turn it
//! lasts; the engine reads each of these fields.
use super::super::*;

/// The shield for already lowered parties.
pub(in crate::oracle::canonical) fn lower_prevent_damage_shield(
    node: &PreventDamageEffectNode,
    amount: Value,
    recipient: Option<Value>,
    source: Option<Value>,
) -> Value {
    let mut shield = json!({
        "kind": "preventDamage",
        "amount": amount,
        "combatOnly": node.combat_only,
        "duration": {"kind": "untilEndOfCurrentTurn"},
    });
    if let Some(recipient) = recipient {
        shield["recipient"] = recipient;
    }
    match source {
        // `a SOURCE of your choice` (CR 609.7a): chosen as the shield is
        // created, by the shared resolution choice.
        Some(source) if source["kind"] == "chosenSource" => {
            shield["sourceChoice"] = json!({"where": source["where"].clone()});
        }
        Some(source) => shield["source"] = source,
        None => {}
    }
    // `dealt to and dealt by PARTY`: a second filter over the same party as
    // the damage source (CR 615.1a).
    if node.recipient_also_source {
        shield["recipientAlsoSource"] = json!(true);
    }
    shield
}

/// The shield for the lowered parties in [`PreventDamageEffectNode::parties`]
/// order. A redirected party turns the prevention into a redirection of the
/// same amount, scope and lifetime (CR 614.9); the engine reads `redirectTo`.
pub(in crate::oracle::canonical) fn lower_damage_shield_parties(
    node: &PreventDamageEffectNode,
    amount: Value,
    parties: Vec<Option<Value>>,
) -> Value {
    let mut parties = parties.into_iter();
    let mut recipient = parties.next().flatten();
    let source = parties.next().flatten();
    let redirect = parties.next().flatten();
    // Several declared recipients: one shield per declared target, each
    // with its share of a division (CR 601.2d, 615.1a).
    if let (Some(DamagePartyNode::Targets(targets)), Some(lowered)) =
        (&node.recipient, recipient.as_mut())
        && targets
            .slots
            .first()
            .is_some_and(|slot| slot.count.is_some() || slot.cardinality.maximum > 1)
        && lowered["kind"] == "chosenTarget"
    {
        lowered["kind"] = json!("chosenTargets");
    }
    let division = node
        .division
        .and_then(|_| recipient.as_ref())
        .and_then(|lowered| lowered["id"].as_str())
        .map(prevention_division_id);
    let mut shield = lower_prevent_damage_shield(node, amount, recipient, source);
    if let Some(redirect) = redirect {
        shield["redirectTo"] = redirect;
    }
    if let Some(division) = division {
        shield["divisionDecisionId"] = json!(division);
    }
    shield
}

/// The decision announcing a division among the targets of `targets_id`.
fn prevention_division_id(targets_id: &str) -> String {
    format!("{targets_id}:division")
}

/// The declarations of one declared party slot of a shield: the target
/// choice with its typed count, then, for a divided recipient, the shares
/// announced with the targets (CR 601.2d, at least 1 each). An unbounded
/// count of a division is bounded by the divided amount.
pub(in crate::oracle::canonical) fn lower_prevention_target_declarations(
    node: &PreventDamageEffectNode,
    recipient_party: bool,
    slot: &TargetSlot,
    target_id: &str,
    candidates: Value,
) -> Option<Vec<Value>> {
    let mut decision = target_decision(
        target_id,
        candidates,
        i64::from(slot.cardinality.minimum),
        i64::from(slot.cardinality.maximum),
    );
    let divided = recipient_party && node.division.is_some();
    let amount = match &node.amount {
        PreventedDamageAmount::Next(atom) => {
            lower_target_count_amount(&NumericExpression::Atom(atom.clone()))
        }
        _ => None,
    };
    if let Some(count) = &slot.count {
        decision["minimum"] = lower_target_count_amount(&count.minimum)?;
        decision["maximum"] = match &count.maximum {
            TargetCountBound::Amount(maximum) => lower_target_count_amount(maximum)?,
            TargetCountBound::Unbounded if divided => amount.clone()?,
            TargetCountBound::Unbounded => lower_unbounded_target_maximum(&decision["candidates"])?,
        };
    }
    let mut decisions = vec![decision];
    if divided {
        decisions.push(json!({
            "kind": "divideQuantityAmongTargets",
            "id": prevention_division_id(target_id),
            "targetsDecisionId": target_id,
            "quantity": amount?,
            "minimumPerTarget": 1,
        }));
    }
    Some(decisions)
}

pub(in crate::oracle::canonical) fn lower_prevention_amount(
    node: &PreventDamageEffectNode,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    match &node.amount {
        PreventedDamageAmount::All => Ok(json!({"kind": "all"})),
        // Only a created next-damage rule reads this placeholder; the engine
        // never accepts it as an amount (CR 615.7).
        PreventedDamageAmount::EventDamage => Ok(json!({"kind": "eventDamage"})),
        PreventedDamageAmount::Next(atom) => lower_targetless_numeric_expression(
            &NumericExpression::Atom(atom.clone()),
            declarations,
        ),
    }
}

/// A party that needs no target declaration or earlier binding.
pub(in crate::oracle::canonical) fn lower_nontargeted_damage_party(
    party: &DamagePartyNode,
) -> Result<Value, TargetlessLoweringError> {
    match party {
        DamagePartyNode::Player(LocalPlayerReference::Controller) => Ok(controller()),
        DamagePartyNode::Player(
            LocalPlayerReference::ControllerOf(_)
            | LocalPlayerReference::ControllerOfQualified(_)
            | LocalPlayerReference::Bound(_),
        )
        | DamagePartyNode::Targets(_) => Err(TargetlessLoweringError::RequiresTarget),
        DamagePartyNode::Object(operand) => lower_nontargeted_permanent_operand(operand),
        // `each creature you control`: one shield per member as the effect
        // resolves, the same collection a damage recipient names.
        DamagePartyNode::Collection {
            objects,
            distributive: true,
        } => lower_targetless_damage_recipient(
            &DamageRecipientNode::EachPermanent(DamageCollectionNode {
                objects: objects.clone(),
                exclude_source: objects.exclude_source,
            }),
            TargetlessDeclarationSupport::None,
        ),
        // `creatures you control`: a scope tested when the damage would be
        // dealt (CR 615.1a).
        DamagePartyNode::Collection {
            objects,
            distributive: false,
        } => {
            let mut scope = lower_permanent_collection(&objects.predicate)
                .ok_or(TargetlessLoweringError::UnsupportedEffect)?;
            if let Some(controller) = objects.controller {
                scope["controller"] = lower_object_controller_scope(controller);
            }
            if objects.exclude_source {
                scope["excludeSource"] = json!(true);
            }
            Ok(scope)
        }
        DamagePartyNode::Players(players) => Ok(lower_player_set_reference(*players)),
        DamagePartyNode::Group(members) => Ok(json!({
            "kind": "anyOf",
            "parties": members
                .iter()
                .map(lower_nontargeted_damage_party)
                .collect::<Result<Vec<_>, _>>()?,
        })),
        // The choice is made on resolution; `lower_prevent_damage_shield`
        // turns this placeholder into the shield's `sourceChoice`.
        DamagePartyNode::ChosenSource(source) => {
            let cursor = OracleTokenCursor::new("prevention.chosen-source.lowering", &[]);
            let filter = lower_chosen_damage_source_filter(&cursor, source)
                .map_err(|_| TargetlessLoweringError::UnsupportedEffect)?;
            Ok(json!({"kind": "chosenSource", "where": filter}))
        }
    }
}

pub(in crate::oracle::canonical) fn lower_targetless_prevent_damage(
    node: &PreventDamageEffectNode,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    let recipient = node
        .recipient
        .as_ref()
        .map(lower_nontargeted_damage_party)
        .transpose()?;
    let source = node
        .source
        .as_ref()
        .map(lower_nontargeted_damage_party)
        .transpose()?;
    let redirect = node
        .redirect
        .as_ref()
        .map(lower_nontargeted_damage_party)
        .transpose()?;
    let amount = lower_prevention_amount(node, declarations)?;
    Ok(lower_damage_shield_parties(
        node,
        amount,
        vec![recipient, source, redirect],
    ))
}

/// The single target slot of a party, if it declares one.
pub(in crate::oracle::canonical) fn damage_party_targets(
    party: &Option<DamagePartyNode>,
) -> Option<&TargetListNode> {
    match party {
        Some(DamagePartyNode::Targets(targets)) => Some(targets),
        _ => None,
    }
}
