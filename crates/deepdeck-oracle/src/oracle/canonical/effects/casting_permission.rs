//! Lower the typed future permission to the existing generic static modifiers.
use super::super::*;
use crate::oracle::{card_structure::static_ability_source_face, syntax::AbilityInput};

pub(in crate::oracle::canonical) enum CastingPermissionProgramAttempt {
    NotClaimed,
    Failed(MachineFailure),
    Parsed(CanonicalRuleDraft),
}
pub(in crate::oracle::canonical) fn try_parse_casting_permission(
    input: &AbilityInput<'_>,
) -> CastingPermissionProgramAttempt {
    let mut cursor = OracleTokenCursor::new("static-casting-permission", input.tokens);
    // `cards exiled with SOURCE` may name the source by its card name.
    cursor.replace_source_names(Some(input.name_links.into()));
    // Spell instructions containing `you may cast` belong to resolution
    // parents. A card's own casting permission is a static ability of any
    // card (CR 113.6), so it is the one kind read on a spell face, written
    // as a permission or as the card's own conditional flash (CR 702.8a). A
    // command-zone face's static ability functions there (CR 113.6, 902.6).
    // A permanent face's `SOURCE has flash as long as ...` stays with the
    // keyword-grant static that already reads it there.
    let kind = static_permission_kind(&cursor, input.name_links, input.name_resolution_failure);
    let permanent_or_command = static_ability_source_face(input.face_type_line);
    let claimed = match kind {
        Some(StaticPermissionKind::SelfCast) => true,
        Some(StaticPermissionKind::SelfFlash) => !permanent_or_command,
        _ => permanent_or_command,
    };
    if !claimed {
        return CastingPermissionProgramAttempt::NotClaimed;
    }
    let node = match try_recognize_static_player_permission(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    ) {
        CastingPermissionRecognition::Parsed(node) => node,
        CastingPermissionRecognition::NotClaimed
        | CastingPermissionRecognition::RejectedEnvelope(_) => {
            return CastingPermissionProgramAttempt::NotClaimed;
        }
        CastingPermissionRecognition::FailedCommitted(f) => {
            return CastingPermissionProgramAttempt::Failed(f);
        }
    };
    match lower_player_permission(&mut cursor, node) {
        Ok(rule) => CastingPermissionProgramAttempt::Parsed(rule),
        Err(f) => CastingPermissionProgramAttempt::Failed(f),
    }
}

/// The static modifiers of an allowance clause held for a created rule's
/// lifetime (CR 611.2a): the same lowering as the static allowance, without
/// its zone of function. A clause whose static form needs a condition or
/// another zone of function is refused.
pub(in crate::oracle::canonical) fn lower_casting_permission_modifiers(
    node: &CastingPermissionNode,
) -> MachineResult<Vec<Value>> {
    let mut cursor = OracleTokenCursor::new("temporary-casting-permission", &[]);
    let draft = lower_casting_permission(&mut cursor, node.clone())?;
    cursor.enter("permission.temporary-capability");
    cursor.require(
        draft.rule["kind"] == "staticAbility"
            && draft.rule["activeWhile"] == active_while_battlefield()
            && draft.rule.get("condition").is_none()
            && node.additional_cost.is_none(),
        "an unconditional allowance without an additional cost the created rule can hold",
    )?;
    Ok(draft.rule["modifiers"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

fn lower_player_permission(
    cursor: &mut OracleTokenCursor<'_>,
    node: PlayerPermissionNode,
) -> MachineResult<CanonicalRuleDraft> {
    match node {
        PlayerPermissionNode::Act(node) => lower_casting_permission(cursor, node),
        PlayerPermissionNode::LookAtLibraryTopAnyTime { actor } => {
            lower_look_permission(cursor, actor)
        }
        // CR 708.5: the holder may look at the matching face-down
        // permanents whenever the static ability applies.
        PlayerPermissionNode::LookAtFaceDownAnyTime { actor, objects } => {
            require_controller_actor(cursor, actor)?;
            cursor.enter("permission.look.face-down-capability");
            let objects = lower_static_permanent_query(cursor, &objects)?;
            Ok(static_permission(
                vec![
                    json!({"kind":"lookAtFaceDownAnyTime", "player":controller(), "objects":objects}),
                ],
                &[
                    "Read the actor, the shared face-down permanent collection and the any-time allowance",
                    "Grant the holder private knowledge of those face-down permanents",
                ],
            ))
        }
        PlayerPermissionNode::CastSelf(node) => lower_self_cast_permission(cursor, &node),
        PlayerPermissionNode::ExertAsAttacks { reflexive } => {
            lower_exert_permission(cursor, reflexive.as_ref())
        }
        PlayerPermissionNode::AssignCombatDamageAsThoughUnblocked => Ok(static_permission(
            vec![json!({"kind":"assignCombatDamageAsThoughUnblocked", "object":self_ref()})],
            &[
                "Read the source operand and the damage-assignment manner",
                "Offer the source's controller an unblocked assignment when it is blocked",
            ],
        )),
        PlayerPermissionNode::MayChooseNotToUntap => Ok(static_permission(
            vec![json!({"kind":"optionalUntap", "object":self_ref()})],
            &[
                "Read the source operand and the untap step of its controller",
                "Offer the controller the choice to leave the source tapped",
            ],
        )),
        PlayerPermissionNode::AlternativeManaCost {
            cost,
            spells,
            one,
            window,
        } => lower_alternative_mana_cost_permission(cursor, &cost, spells, one, window),
        PlayerPermissionNode::Conjoined(nodes) => lower_conjoined_permissions(cursor, nodes),
        // CR 609.4b: the allowance applies to each matching spell the
        // source's controller casts while the static ability applies.
        // `players may`: every player holds it; an allowance without a
        // scope rewrites every mana payment, `to activate abilities of
        // PERMANENTS` only the activation costs of those permanents.
        PlayerPermissionNode::SpendManaAsThough {
            holder,
            allowance,
            scope,
        } => {
            let player = match holder {
                SpendAllowanceHolder::Controller => controller(),
                SpendAllowanceHolder::EachPlayer => json!({ "kind": "eachPlayer" }),
            };
            let mut modifier = json!({
                "kind": "spendManaAsThough",
                "player": player,
                "allowance": lower_mana_spend_allowance(&allowance),
            });
            match scope {
                SpendAllowanceScope::Spells(spells) => {
                    modifier["where"] = require_spell_predicate(
                        cursor,
                        &SpellCastQueryNode {
                            predicate: spells,
                            caster: None,
                        },
                    )?;
                }
                SpendAllowanceScope::Activations(objects) => {
                    cursor.enter("permission.spending.ability-sources-capability");
                    modifier["payments"] = json!("activations");
                    modifier["abilitySources"] = lower_static_permanent_query(cursor, &objects)?;
                }
                SpendAllowanceScope::EveryPayment => {
                    modifier["payments"] = json!("all");
                }
            }
            Ok(static_permission(
                vec![modifier],
                &[
                    "Read the holder, the shared spending allowance and its payment scope",
                    "Rewrite the mana costs of each payment the scope covers",
                ],
            ))
        }
        // CR 302.6: the holder pays the selected creatures' tap-symbol costs
        // despite summoning sickness.
        PlayerPermissionNode::ActivateAsThoughHaste { objects } => {
            cursor.enter("permission.haste-activation.objects-capability");
            let objects = lower_static_permanent_query(cursor, &objects)?;
            Ok(static_permission(
                vec![json!({"kind":"activateAsThoughHaste", "objects":objects})],
                &[
                    "Read the shared permanent collection and the haste manner",
                    "Lift summoning sickness from tap-symbol costs of those permanents only",
                ],
            ))
        }
        PlayerPermissionNode::ActivationAllowance {
            abilities,
            own_source,
            allowance,
        } => Ok(static_permission(
            vec![lower_activation_allowance(
                cursor, &abilities, own_source, allowance,
            )?],
            &[
                "Read the shared activated-ability population and the allowance",
                "Replace the class's sorcery timing or extend its once-each-turn limit for the holder",
            ],
        )),
    }
}

/// Allowances granted by one static ability: each lowers alone, and the
/// ability carries every modifier. Only unconditional battlefield statics
/// combine (a part with its own zone of function or condition is refused).
fn lower_conjoined_permissions(
    cursor: &mut OracleTokenCursor<'_>,
    nodes: Vec<PlayerPermissionNode>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut modifiers = Vec::new();
    let mut operations = Vec::new();
    for node in nodes {
        let draft = lower_player_permission(cursor, node)?;
        cursor.enter("permission.conjunction-capability");
        cursor.require(
            draft.rule["kind"] == "staticAbility"
                && draft.rule["activeWhile"] == active_while_battlefield()
                && draft.rule.get("condition").is_none(),
            "allowances that are unconditional statics of the permanent",
        )?;
        modifiers.extend(
            draft.rule["modifiers"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        operations.extend(draft.operations);
    }
    let operations = operations.iter().map(String::as_str).collect::<Vec<_>>();
    Ok(static_permission(modifiers, &operations))
}

fn static_permission(modifiers: Vec<Value>, operations: &[&str]) -> CanonicalRuleDraft {
    draft(
        json!({
            "kind":"staticAbility", "source":self_ref(), "activeWhile":active_while_battlefield(),
            "modifiers":modifiers
        }),
        operations,
    )
}

/// The runtime binds these modifiers to the source's controller only.
fn require_controller_actor(
    cursor: &mut OracleTokenCursor<'_>,
    actor: CastingPermissionActorNode,
) -> MachineResult<()> {
    cursor.enter("permission.actor-capability");
    cursor.require(
        actor == CastingPermissionActorNode::Controller,
        "the permanent's controller as the holder of this permission",
    )
}

fn lower_look_permission(
    cursor: &mut OracleTokenCursor<'_>,
    actor: CastingPermissionActorNode,
) -> MachineResult<CanonicalRuleDraft> {
    require_controller_actor(cursor, actor)?;
    Ok(static_permission(
        vec![json!({"kind":"lookAtTopLibrary", "player":controller()})],
        &[
            "Read the actor, the shared library-top operand and the any-time allowance",
            "Grant private knowledge of the top card without moving it",
        ],
    ))
}

fn require_spell_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    spells: &SpellCastQueryNode,
) -> MachineResult<Value> {
    cursor.enter("permission.cast.predicate-capability");
    cursor.require(
        !object_predicate_uses_chosen_type(&spells.predicate),
        "a static predicate without a resolution-time chosen type",
    )?;
    lower_permission_spell_predicate(cursor, spells)
}

/// The spells of a permission a permanent's own static ability holds. `of
/// the chosen type` is the quality stored as that permanent entered, which
/// the runtime binds into its rules (CR 614.12a).
fn lower_permission_spell_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    spells: &SpellCastQueryNode,
) -> MachineResult<Value> {
    cursor.enter("permission.cast.predicate-capability");
    cursor.require(
        domain_filter_is_representable(&spells.predicate),
        "a spell predicate preserving Boolean domain identities",
    )?;
    cursor.require(
        !object_predicate_uses_x(&spells.predicate),
        "a bound static predicate without a declaration-local variable",
    )?;
    Ok(lower_spell_object_predicate(&spells.predicate).unwrap_or(Value::Null))
}

fn object_predicate_uses_chosen_type(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::ChosenCreatureType | ObjectPredicate::ChosenColor => true,
        ObjectPredicate::Not(child) => object_predicate_uses_chosen_type(child),
        ObjectPredicate::Intersection(children) | ObjectPredicate::Union(children) => {
            children.iter().any(object_predicate_uses_chosen_type)
        }
        _ => false,
    }
}

fn lower_casting_permission(
    cursor: &mut OracleTokenCursor<'_>,
    node: CastingPermissionNode,
) -> MachineResult<CanonicalRuleDraft> {
    // A turn window is the zone permission's usage limit; the other routes
    // have no window field.
    cursor.enter("permission.window-capability");
    cursor.require(
        node.window == PermissionTurnWindowNode::Always
            || matches!(
                node.origin,
                PermissionOriginNode::Zone(_) | PermissionOriginNode::LinkedExile { .. }
            ),
        "a turn window over a permission to cast from a graveyard or exile",
    )?;
    match node.origin {
        PermissionOriginNode::LibraryTop => lower_library_top_permission(cursor, node),
        // A flash grant lifts only the timing restriction wherever the spell
        // may otherwise be cast (CR 702.8a), for the controller or for a
        // player set (`Players may cast enchantment spells as though they
        // had flash`); it names no zone.
        PermissionOriginNode::UsualZone
            if node.base_cost == CastingBaseCostPolicyNode::Printed && node.as_though_flash =>
        {
            lower_flash_timing_permission(cursor, node)
        }
        PermissionOriginNode::UsualZone => lower_zone_permission(cursor, node, CardZoneName::Hand),
        PermissionOriginNode::Zone(zone) => lower_zone_permission(cursor, node, zone),
        PermissionOriginNode::LinkedExile { owned } => {
            lower_linked_exile_permission(cursor, node, owned)
        }
    }
}

/// The cards a linked ability of the source exiled (CR 607.2a), whoever owns
/// them: spells are cast for their costs (CR 601.2a), lands use a land play
/// (CR 305.1). The card composition pairs the reader with the exiling
/// ability of its face.
fn lower_linked_exile_permission(
    cursor: &mut OracleTokenCursor<'_>,
    node: CastingPermissionNode,
    owned: bool,
) -> MachineResult<CanonicalRuleDraft> {
    require_controller_actor(cursor, node.actor)?;
    cursor.enter("permission.linked-exile.policy-capability");
    cursor.require(
        node.base_cost == CastingBaseCostPolicyNode::Printed && node.additional_cost.is_none(),
        "the printed costs of the cards exiled with the source",
    )?;
    let mut cards = json!({"kind":"cardsExiledWithSource", "link":"pair"});
    if owned {
        cards["owner"] = controller();
    }
    let mut modifiers = Vec::new();
    for action in &node.actions {
        let mut modifier = json!({
            "kind":"castingPermission", "players":controller(),
            "sourceZone":CardZoneName::Exile.ir_name(), "cards":cards,
            "where":Value::Null, "withoutPayingManaCost":false, "asThoughFlash":false
        });
        match action {
            PermittedActionNode::Cast { spells, scope } => {
                cursor.enter("permission.linked-exile.cast-scope");
                cursor.require(
                    spells.caster.is_none()
                        && match scope {
                            PermittedSpellScopeNode::Each => true,
                            PermittedSpellScopeNode::One => node.window.once_each_turn(),
                            PermittedSpellScopeNode::FirstEachTurn => false,
                        },
                    "the permission actor without a second caster relation",
                )?;
                modifier["where"] = require_spell_predicate(cursor, spells)?;
                modifier["asThoughFlash"] = json!(node.as_though_flash);
                if let Some(allowance) = &node.spending {
                    modifier["spendManaAsThough"] = lower_mana_spend_allowance(allowance);
                }
            }
            PermittedActionNode::Play { cards } => {
                cursor.enter("permission.linked-exile.play-capability");
                cursor.require(
                    *cards == ObjectPredicate::CardType(ObjectCardType::Land)
                        && !node.as_though_flash
                        && !node.window.once_each_turn(),
                    "land plays with printed timing, not counted by a once-each-turn window",
                )?;
                modifier["action"] = json!("playLand");
            }
        }
        if node.window.controller_turns_only() {
            modifier["duringControllerTurnOnly"] = json!(true);
        }
        if node.window.once_each_turn() {
            modifier["onceEachTurn"] = json!(true);
        }
        modifiers.push(modifier);
    }
    Ok(static_permission(
        modifiers,
        &[
            "Read the permitted actions and the linked exile of the source",
            "Pair the reader with the ability of its face that exiles",
            "Allow each exiled card, whoever owns it, for its printed costs",
        ],
    ))
}

/// Spells cast from their usual zone keep every other casting rule; only the
/// timing restriction is lifted (CR 702.8a), optionally for the first
/// matching spell the controller casts each turn.
fn lower_flash_timing_permission(
    cursor: &mut OracleTokenCursor<'_>,
    node: CastingPermissionNode,
) -> MachineResult<CanonicalRuleDraft> {
    // The grantees: the controller, or the player set the actor names,
    // relative to the permission's controller.
    let players = match node.actor {
        CastingPermissionActorNode::Controller => None,
        CastingPermissionActorNode::Set(PlayerSetReferenceNode::EachPlayer) => {
            Some(json!({"kind":"eachPlayer"}))
        }
        CastingPermissionActorNode::Set(PlayerSetReferenceNode::OpponentsOfAbilityController) => {
            Some(json!({"kind":"opponentsOf","player":controller()}))
        }
        CastingPermissionActorNode::Set(_) => {
            cursor.enter("permission.flash.grantees");
            return Err(cursor.fail("the controller, each player or the controller's opponents"));
        }
    };
    let mut modifiers = Vec::new();
    for action in &node.actions {
        cursor.enter("permission.flash.action-capability");
        let PermittedActionNode::Cast { spells, scope } = action else {
            return Err(cursor.fail("a cast action for a flash timing permission"));
        };
        cursor.require(
            spells.caster.is_none() && *scope != PermittedSpellScopeNode::One,
            "the permission actor without a second caster relation, over each matching spell",
        )?;
        let filter = require_spell_predicate(cursor, spells)?;
        let mut modifier = json!({
            "kind":"grantFlashCasting", "player":controller(), "where":filter,
            "firstEachTurn":*scope == PermittedSpellScopeNode::FirstEachTurn
        });
        if let Some(players) = &players {
            modifier["players"] = players.clone();
        }
        modifiers.push(modifier);
    }
    Ok(static_permission(
        modifiers,
        &[
            "Read the actor, the shared spell query and its optional spell-history ordinal",
            "Lift only the casting-time restriction for its grantees; costs and zones are unchanged",
        ],
    ))
}

/// Only the top card is available; lands are played and other cards cast
/// (CR 305.1, 601.2a). A cast permission never admits a land card.
fn lower_library_top_permission(
    cursor: &mut OracleTokenCursor<'_>,
    node: CastingPermissionNode,
) -> MachineResult<CanonicalRuleDraft> {
    require_controller_actor(cursor, node.actor)?;
    cursor.enter("permission.library-top.policy-capability");
    cursor.require(
        node.base_cost == CastingBaseCostPolicyNode::Printed,
        "printed costs from the top of a library",
    )?;
    // The flash manner and an additional cost amend the spells cast from
    // the top (CR 702.8a, 601.2f); a land play has neither.
    let amends_casts = node.as_though_flash || node.additional_cost.is_some();
    cursor.enter("permission.library-top.cast-amendment");
    cursor.require(
        !amends_casts
            || node
                .actions
                .iter()
                .all(|action| matches!(action, PermittedActionNode::Cast { .. })),
        "a flash manner or an additional cost only over spells cast from the top",
    )?;
    let additional_cost = node
        .additional_cost
        .as_ref()
        .map(|cost| lower_permission_additional_cost(cursor, cost))
        .transpose()?;
    let mut filters = Vec::new();
    for action in &node.actions {
        match action {
            PermittedActionNode::Cast { spells, scope } => {
                cursor.enter("permission.library-top.cast-scope");
                cursor.require(
                    *scope == PermittedSpellScopeNode::Each && spells.caster.is_none(),
                    "every matching spell, without a spell-history ordinal",
                )?;
                let spell = lower_permission_spell_predicate(cursor, spells)?;
                let nonland = not(card_type(ObjectCardType::Land.ir_name()));
                filters.push(if spell.is_null() {
                    nonland
                } else {
                    and(vec![nonland, spell])
                });
            }
            PermittedActionNode::Play { cards } => {
                cursor.enter("permission.library-top.play-predicate");
                cursor.require(
                    domain_filter_is_representable(cards),
                    "a card predicate preserving Boolean domain identities",
                )?;
                filters.push(lower_card_object_predicate(cards));
            }
        }
    }
    let filter = if filters.len() == 1 {
        filters.pop().expect("one library-top filter")
    } else {
        or(filters)
    };
    let mut modifier =
        json!({"kind":"playCardsFromTopLibrary", "player":controller(), "where":filter});
    if node.as_though_flash {
        modifier["asThoughFlash"] = json!(true);
    }
    if let Some(cost) = additional_cost {
        modifier["additionalCost"] = cost;
    }
    Ok(static_permission(
        vec![modifier],
        &[
            "Read the actor, each permitted play/cast action and the library-top origin",
            "Compose one card filter: played cards as read, cast cards restricted to nonlands",
            "Carry the timing manner and the shared additional payment of the cast spells",
        ],
    ))
}

fn lower_zone_permission(
    cursor: &mut OracleTokenCursor<'_>,
    node: CastingPermissionNode,
    zone: CardZoneName,
) -> MachineResult<CanonicalRuleDraft> {
    cursor.enter("permission.cast.zone-capability");
    cursor.require(
        matches!(
            zone,
            CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Exile
        ),
        "a runtime-supported casting zone: hand, graveyard or exile",
    )?;
    cursor.enter("permission.cast.waived-base-zone-capability");
    cursor.require(
        node.base_cost != CastingBaseCostPolicyNode::WithoutManaCost || zone == CardZoneName::Hand,
        "waived base cost from hand; free nonhand casting is not yet proved by the public pipeline",
    )?;
    let players = match node.actor {
        CastingPermissionActorNode::Controller => controller(),
        CastingPermissionActorNode::Set(PlayerSetReferenceNode::EachPlayer) => {
            json!({"kind":"eachPlayer"})
        }
        CastingPermissionActorNode::Set(PlayerSetReferenceNode::OpponentsOfAbilityController) => {
            json!({"kind":"opponentsOf","player":controller()})
        }
        CastingPermissionActorNode::Set(players) => lower_player_set_reference(players),
    };
    cursor.enter("permission.cast.additional-cost-capability");
    cursor.require(
        node.additional_cost.is_none() || zone != CardZoneName::Hand,
        "an additional cost of spells cast from a graveyard or exile",
    )?;
    let additional_cost = node
        .additional_cost
        .as_ref()
        .map(|cost| lower_permission_additional_cost(cursor, cost))
        .transpose()?;
    let mut modifiers = Vec::new();
    for action in &node.actions {
        match action {
            PermittedActionNode::Cast { spells, scope } => {
                cursor.enter("permission.cast.spell-query-scope");
                cursor.require(
                    spells.caster.is_none()
                        && match scope {
                            PermittedSpellScopeNode::Each => true,
                            // One spell per use: the once-per-turn window
                            // counts the uses (CR 611.3a).
                            PermittedSpellScopeNode::One => node.window.once_each_turn(),
                            PermittedSpellScopeNode::FirstEachTurn => false,
                        },
                    "the permission actor without a second caster relation",
                )?;
                let filter = require_spell_predicate(cursor, spells)?;
                let mut modifier = json!({
                    "kind":"castingPermission", "players":players, "sourceZone":zone.ir_name(),
                    "where":filter,
                    "withoutPayingManaCost":node.base_cost == CastingBaseCostPolicyNode::WithoutManaCost,
                    "asThoughFlash":node.as_though_flash
                });
                if node.window.controller_turns_only() {
                    modifier["duringControllerTurnOnly"] = json!(true);
                }
                if node.window.once_each_turn() {
                    modifier["onceEachTurn"] = json!(true);
                }
                if let Some(cost) = &additional_cost {
                    modifier["additionalCost"] = cost.clone();
                }
                modifiers.push(modifier);
            }
            PermittedActionNode::Play { cards } => {
                // Playing a land from a graveyard (CR 305.1) is a land play;
                // other played cards from a graveyard have no represented route.
                cursor.enter("permission.play.zone-capability");
                cursor.require(
                    zone == CardZoneName::Graveyard
                        && *cards == ObjectPredicate::CardType(ObjectCardType::Land)
                        && node.base_cost == CastingBaseCostPolicyNode::Printed
                        && !node.as_though_flash
                        && node.additional_cost.is_none()
                        && node.window == PermissionTurnWindowNode::Always,
                    "land plays from a graveyard with printed timing",
                )?;
                require_controller_actor(cursor, node.actor)?;
                modifiers.push(json!({"kind":"playLandsFromGraveyard", "player":controller()}));
            }
        }
    }
    Ok(static_permission(
        modifiers,
        &[
            "Read the actor, each permitted action, the shared query, source zone and base-cost policy independently",
            "Preserve normal casting timing; additional costs use the ordinary casting-cost pipeline",
            "A static future permission does not execute optional effects at resolution",
        ],
    ))
}

/// One additional cost of the spells a permission casts (CR 601.2f, 118.8),
/// projected from the shared payment action onto the casting schema the
/// runtime pays while casting: life, one sacrificed permanent the caster
/// controls, or one counter removed from a creature the caster controls.
/// Any other payment has no casting route and is refused.
fn lower_permission_additional_cost(
    cursor: &mut OracleTokenCursor<'_>,
    cost: &PaymentActionNode,
) -> MachineResult<Value> {
    cursor.enter("permission.additional-cost-capability");
    match cost {
        PaymentActionNode::Pay(ResourcePaymentNode::Life(life)) => {
            let amount = life
                .fixed_amount()
                .filter(|amount| *amount > 0)
                .ok_or_else(|| cursor.fail("a positive fixed life payment"))?;
            Ok(json!({"kind":"payLife", "amount":{"kind":"integer","value":amount}}))
        }
        PaymentActionNode::Sacrifice(PaymentObjectsNode::Chosen(chosen)) => {
            let PaymentObjectFilter::Permanents(query) = &chosen.filter else {
                return Err(cursor.fail("a permanent the caster controls"));
            };
            cursor.require(
                chosen.count.clone().literal() == Some(1)
                    && !chosen.exclude_source
                    && chosen.method == CollectionSelectionMethod::Choice
                    && matches!(
                        query.controller,
                        None | Some(ObjectControllerScope::AbilityController)
                    )
                    && !query.exclude_source
                    && query.predicate.supports_domain(ObjectKind::Permanent)
                    && query.predicate.has_nominal_head()
                    && domain_filter_is_representable(&query.predicate)
                    && !object_predicate_uses_x(&query.predicate),
                "one permanent the caster chooses among those they control",
            )?;
            Ok(json!({
                "kind":"sacrificePermanent",
                "where":lower_permanent_object_predicate(&query.predicate),
            }))
        }
        PaymentActionNode::RemoveCounters(removal) => {
            let creature_you_control = match &removal.holder {
                CounterHolderNode::One(query) => {
                    query.predicate == ObjectPredicate::CardType(ObjectCardType::Creature)
                        && matches!(
                            query.controller,
                            None | Some(ObjectControllerScope::AbilityController)
                        )
                        && !query.exclude_source
                }
                CounterHolderNode::Source(_) | CounterHolderNode::Among(_) => false,
            };
            cursor.require(
                creature_you_control && removal.counter.is_none(),
                "a counter of any kind removed from one creature the caster controls",
            )?;
            let count = cursor.require_value(
                removal.count.clone().literal().filter(|count| *count == 1),
                "exactly one removed counter",
            )?;
            Ok(json!({"kind":"removeCountersFromControlledCreatures", "count":count}))
        }
        _ => Err(cursor.fail(
            "an additional casting cost of life, one sacrificed permanent or one removed counter",
        )),
    }
}

/// The card's own casting permission (CR 601.3): a static ability that
/// functions from the zone it names (CR 113.6), or from the hand for the
/// timing manner alone (CR 702.8a). Its condition is the shared static
/// condition, checked where the permission functions.
fn lower_self_cast_permission(
    cursor: &mut OracleTokenCursor<'_>,
    node: &SelfCastPermissionNode,
) -> MachineResult<CanonicalRuleDraft> {
    let condition = node
        .condition
        .as_ref()
        .map(|condition| {
            lower_sentence_condition(
                cursor,
                condition,
                &ConditionObjectBindings {
                    permanent_targets: &[],
                    card_targets: &[],
                    card_focus: None,
                    previous_action_result: None,
                },
            )
        })
        .transpose()?;
    let (zone, modifier) = match node.origin {
        Some(zone) => {
            cursor.enter("permission.self-cast.manner-capability");
            cursor.require(
                !node.as_though_flash && node.timing_cost.is_none(),
                "printed timing for a card cast from its own permission zone",
            )?;
            (
                zone.ir_name(),
                json!({
                    "kind":"castingPermission", "players":controller(),
                    "sourceZone":zone.ir_name(), "where":Value::Null, "object":self_ref(),
                    "withoutPayingManaCost":false, "asThoughFlash":false
                }),
            )
        }
        None => {
            let mut modifier = json!({"kind":"castAsThoughFlash", "object":self_ref()});
            if let Some(cost) = &node.timing_cost {
                // CR 601.2f: an increase paid only when the permission is
                // what lets the spell be cast at that time.
                modifier["additionalManaCost"] = json!(cost.as_oracle_cost());
            }
            if node.off_timing_sacrifice {
                // The permanent of a spell cast when a sorcery couldn't
                // have been is sacrificed at the next cleanup step.
                modifier["offTimingSacrifice"] = json!("cleanup");
            }
            (CardZoneName::Hand.ir_name(), modifier)
        }
    };
    let mut modifier = modifier;
    if let Some(keyword) = node.using_keyword {
        // `using its bestow ability` (CR 702.103a): only bestowed casts.
        cursor.enter("permission.self-cast.using-keyword");
        cursor.require(
            keyword == CastingKeyword::Bestow && node.origin.is_some(),
            "a self cast from a zone using its bestow ability (no other keyword route has a runtime)",
        )?;
        modifier["usingKeyword"] = json!("bestow");
    }
    let mut rule = json!({
        "kind":"staticAbility", "source":self_ref(),
        "activeWhile":{"kind":"inZone", "object":self_ref(), "zone":{"kind":zone}},
        "modifiers":[modifier],
    });
    if let Some(alternative) = node.alternative_origin {
        // One permission per zone; the ability functions from both.
        let mut second = rule["modifiers"][0].clone();
        second["sourceZone"] = json!(alternative.ir_name());
        rule["activeWhile"]["zone"]["kind"] = json!("graveyardOrExile");
        rule["modifiers"] = json!([rule["modifiers"][0], second]);
    }
    if let Some(condition) = condition {
        rule["condition"] = condition;
    }
    Ok(draft(
        rule,
        &[
            "Read the source operand, its origin zone, timing manner and condition independently",
            "Function from that zone; costs and other casting rules are unchanged",
        ],
    ))
}

/// CR 701.43, 508.1g, 603.12: the attack-declaration option, and the
/// reflexive ability it creates when the creature is exerted. The reflexive
/// program is the shared effect program lowered as a triggered body.
fn lower_exert_permission(
    cursor: &mut OracleTokenCursor<'_>,
    reflexive: Option<&EffectProgramNode>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut modifier = json!({"kind":"exertAsAttacks", "object":self_ref()});
    if let Some(program) = reflexive {
        let lowered = lower_effect_program(cursor, program)?;
        cursor.enter("permission.exert.reflexive-lowering");
        cursor.require(
            !lowered.effects.is_empty(),
            "at least one executable reflexive action",
        )?;
        let mut ability = json!({
            "kind":"triggeredAbility", "source":self_ref(),
            "event":{"kind":"reflexiveTriggerCreated", "object":self_ref()},
            "effects":lowered.effects,
        });
        if !lowered.decisions.is_empty() {
            ability["declaration"] =
                json!({"kind":"castingDeclaration", "decisions":lowered.decisions});
        }
        modifier["reflexive"] = ability;
    }
    Ok(static_permission(
        vec![modifier],
        &[
            "Read the source operand and the attack-declaration timing",
            "Compose the optional reflexive program with the shared effect program",
        ],
    ))
}

/// CR 118.9: an alternative cost for each matching spell its controller
/// casts from hand. The base cost is waived and the alternative mana is the
/// cost the static permission names.
fn lower_alternative_mana_cost_permission(
    cursor: &mut OracleTokenCursor<'_>,
    cost: &ManaCostNode,
    spells: ObjectPredicate,
    one: bool,
    window: PermissionTurnWindowNode,
) -> MachineResult<CanonicalRuleDraft> {
    // `you cast from your hand`: the cast origin member is the permission's
    // zone. A hand origin waives the base of a cast the hand already permits;
    // an exile or graveyard origin is an alternative cost only for casts some
    // other permission allows from there (CR 118.9, 601.2a-b).
    cursor.enter("permission.alternative-cost.origin");
    let (spells, origin) = split_cast_origin(&spells)
        .ok_or_else(|| cursor.fail("one cast origin among the spell query's conditions"))?;
    let mut zone = CastOriginZone::Hand;
    if let Some((origin, negated)) = origin {
        if origin.zone == CastOriginZone::Library {
            return Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::PermissionWindow,
                "an alternative mana cost for spells cast from a library",
            ));
        }
        cursor.require(!negated, "a positive cast origin")?;
        cursor.require(
            origin.caster_owned == (origin.zone != CastOriginZone::Exile),
            "a cast origin in the caster's own hand or graveyard, or in exile",
        )?;
        zone = origin.zone;
    }
    cursor.enter("permission.alternative-cost.scope");
    cursor.require(
        !one || window.once_each_turn(),
        "one spell per use only under a once-each-turn window",
    )?;
    let filter = require_spell_predicate(
        cursor,
        &SpellCastQueryNode {
            predicate: spells,
            caster: None,
        },
    )?;
    let mut modifier = if zone == CastOriginZone::Hand {
        json!({
            "kind":"castingPermission", "players":controller(), "sourceZone":"hand",
            "where":filter, "withoutPayingManaCost":true, "asThoughFlash":false,
            "alternativeManaCost":cost.as_oracle_cost(),
        })
    } else {
        json!({
            "kind":"alternativeCastingCost", "players":controller(),
            "sourceZone":zone.ir_name(), "where":filter,
            "alternativeManaCost":cost.as_oracle_cost(),
        })
    };
    if window.controller_turns_only() {
        modifier["duringControllerTurnOnly"] = json!(true);
    }
    if window.once_each_turn() {
        modifier["onceEachTurn"] = json!(true);
    }
    Ok(static_permission(
        vec![modifier],
        &[
            "Read the alternative mana cost and the shared spell query of the controller's casts",
            "Waive the printed mana cost and pay the named mana instead",
        ],
    ))
}
