//! Runtime proofs of the static scoped prevention filter (CR 615.1a): the
//! damage kind, the recipient and the source are independent slots, each
//! evaluated relative to the prevention's source when damage would be dealt.
use super::*;

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.into(),
        name: id.into(),
        type_line: type_line.into(),
        mana_cost: "{1}".into(),
        power: type_line.contains("Creature").then(|| "2".into()),
        toughness: type_line.contains("Creature").then(|| "4".into()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules: Vec::new(),
    }
}

fn game() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Enchantment"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        615,
    )
    .unwrap()
}

fn static_rule(modifiers: Vec<Value>) -> Value {
    json!({
        "kind": "staticAbility",
        "source": {"kind": "self"},
        "activeWhile": {"kind": "inZone", "object": {"kind": "self"}, "zone": {"kind": "battlefield"}},
        "modifiers": modifiers,
    })
}

fn put(
    e: &mut GameEngine,
    owner: usize,
    id: &str,
    type_line: &str,
    rules: Vec<Value>,
    attached: Option<&str>,
) -> String {
    let mut d = definition(id, type_line);
    d.rules = rules;
    for rule in &d.rules {
        assert!(battlefield_static_rule_supported(rule), "{rule}");
    }
    let mut card = card_instance(
        &format!("player-{owner}"),
        &d,
        200 + e.state.players[owner].battlefield.len(),
    );
    card.attached_to = attached.map(str::to_owned);
    e.prepare_battlefield_entry_identity(&mut card);
    let instance_id = card.instance_id.clone();
    e.state.players[owner].battlefield.push(card);
    instance_id
}

fn damage(e: &GameEngine, instance_id: &str) -> i32 {
    e.state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == instance_id)
        .map(|card| card.damage_marked)
        .expect("permanent on the battlefield")
}

fn permanent(id: &str) -> TargetRef {
    TargetRef::Permanent {
        instance_id: id.to_string(),
    }
}

fn player(index: usize) -> TargetRef {
    TargetRef::Player {
        player_id: format!("player-{index}"),
    }
}

/// `Prevent all damage that would be dealt to this creature by Walls.`
/// shape: only a source satisfying the selector is prevented.
#[test]
fn source_slot_scopes_the_prevention_to_matching_sources() {
    let mut e = game();
    let guarded = put(
        &mut e,
        0,
        "guarded",
        "Creature - Test",
        vec![static_rule(vec![json!({
            "kind": "preventScopedDamage",
            "damage": "any",
            "recipients": {"objects": {"kind": "self"}},
            "sources": {"kind": "permanents", "where": {"kind": "cardTypeContains", "value": "Artifact"}},
        })])],
        None,
    );
    let artifact = put(
        &mut e,
        1,
        "artifact-source",
        "Artifact Creature - Golem",
        vec![],
        None,
    );
    let creature = put(
        &mut e,
        1,
        "creature-source",
        "Creature - Bear",
        vec![],
        None,
    );
    e.deal_damage_amount_with_kind(permanent(&guarded), 2, &artifact, false)
        .unwrap();
    assert_eq!(damage(&e, &guarded), 0, "an artifact source is prevented");
    e.deal_damage_amount_with_kind(permanent(&guarded), 1, &creature, false)
        .unwrap();
    assert_eq!(damage(&e, &guarded), 1, "another source still deals damage");
}

/// `Prevent all noncombat damage that would be dealt to other creatures you
/// control.`: combat damage and the source itself are outside the scope.
#[test]
fn damage_kind_and_recipient_slots_are_independent() {
    let mut e = game();
    let shield = put(
        &mut e,
        0,
        "shield",
        "Creature - Test",
        vec![static_rule(vec![json!({
            "kind": "preventScopedDamage",
            "damage": "noncombat",
            "recipients": {"objects": {
                "kind": "permanents",
                "controller": {"kind": "controllerOf", "object": {"kind": "self"}},
                "where": {"kind": "cardTypeContains", "value": "Creature"},
                "excludeSource": true,
            }},
        })])],
        None,
    );
    let ally = put(&mut e, 0, "ally", "Creature - Bear", vec![], None);
    let enemy = put(&mut e, 1, "enemy", "Creature - Bear", vec![], None);
    e.deal_damage_amount_with_kind(permanent(&ally), 2, &enemy, false)
        .unwrap();
    assert_eq!(
        damage(&e, &ally),
        0,
        "noncombat damage to another creature you control"
    );
    e.deal_damage_amount_with_kind(permanent(&ally), 1, &enemy, true)
        .unwrap();
    assert_eq!(damage(&e, &ally), 1, "combat damage is outside the scope");
    e.deal_damage_amount_with_kind(permanent(&shield), 1, &enemy, false)
        .unwrap();
    assert_eq!(damage(&e, &shield), 1, "the source is not another creature");
}

/// `Prevent all combat damage that would be dealt to and dealt by enchanted
/// creature.`: two scopes of one attachment subject, re-read as the Aura
/// moves.
#[test]
fn dealt_to_and_dealt_by_scopes_follow_the_attachment() {
    let mut e = game();
    let first = put(&mut e, 0, "first", "Creature - Bear", vec![], None);
    let second = put(&mut e, 1, "second", "Creature - Bear", vec![], None);
    let attached = json!({"kind": "attachedPermanent", "attachment": {"kind": "self"}});
    let aura = put(
        &mut e,
        0,
        "aura",
        "Enchantment - Aura",
        vec![static_rule(vec![
            json!({"kind": "preventScopedDamage", "damage": "combat", "recipients": {"objects": attached.clone()}}),
            json!({"kind": "preventScopedDamage", "damage": "combat", "sources": attached}),
        ])],
        Some(&first),
    );
    e.deal_damage_amount_with_kind(permanent(&second), 2, &first, true)
        .unwrap();
    assert_eq!(
        damage(&e, &second),
        0,
        "combat damage dealt by the enchanted creature"
    );
    e.deal_damage_amount_with_kind(permanent(&first), 2, &second, true)
        .unwrap();
    assert_eq!(
        damage(&e, &first),
        0,
        "combat damage dealt to the enchanted creature"
    );
    e.deal_damage_amount_with_kind(permanent(&second), 1, &first, false)
        .unwrap();
    assert_eq!(
        damage(&e, &second),
        1,
        "noncombat damage is outside the scope"
    );
    let aura_card = e.state.players[0]
        .battlefield
        .iter_mut()
        .find(|card| card.instance_id == aura)
        .unwrap();
    aura_card.attached_to = Some(second.clone());
    e.deal_damage_amount_with_kind(permanent(&first), 2, &second, true)
        .unwrap();
    assert_eq!(
        damage(&e, &first),
        0,
        "the new enchanted creature deals no combat damage"
    );
}

/// `Prevent all damage that would be dealt to you by creatures.` shape:
/// the player slot follows the prevention source's controller.
#[test]
fn player_recipient_slot_reads_the_controller_population() {
    let mut e = game();
    put(
        &mut e,
        0,
        "ward",
        "Enchantment",
        vec![static_rule(vec![json!({
            "kind": "preventScopedDamage",
            "damage": "any",
            "recipients": {"player": {"kind": "controllerOf", "object": {"kind": "self"}}},
            "sources": {"kind": "permanents", "where": {"kind": "cardTypeContains", "value": "Creature"}},
        })])],
        None,
    );
    let creature = put(&mut e, 1, "creature", "Creature - Bear", vec![], None);
    let artifact = put(&mut e, 1, "rock", "Artifact", vec![], None);
    e.deal_damage_amount_with_kind(player(0), 3, &creature, false)
        .unwrap();
    assert_eq!(
        e.state.players[0].life, 20,
        "creature damage to you is prevented"
    );
    e.deal_damage_amount_with_kind(player(0), 2, &artifact, false)
        .unwrap();
    assert_eq!(
        e.state.players[0].life, 18,
        "another source is not in scope"
    );
    e.deal_damage_amount_with_kind(player(1), 1, &creature, false)
        .unwrap();
    assert_eq!(
        e.state.players[1].life, 19,
        "another player is not in scope"
    );
}

#[test]
fn unscoped_or_malformed_filters_are_not_supported() {
    for modifier in [
        json!({"kind": "preventScopedDamage", "damage": "any"}),
        json!({"kind": "preventScopedDamage", "damage": "ranged", "sources": {"kind": "self"}}),
        json!({"kind": "preventScopedDamage", "damage": "any", "recipients": {"objects": {"kind": "self"}, "player": {"kind": "controllerOf", "object": {"kind": "self"}}}}),
    ] {
        assert!(
            !battlefield_static_rule_supported(&static_rule(vec![modifier.clone()])),
            "{modifier}"
        );
    }
}

/// `During your turn, prevent all damage that would be dealt to this
/// creature.` (Guardian Naga): the wrapper's gate is the rule's condition,
/// re-evaluated whenever damage would be dealt, so the turn toggles it.
#[test]
fn rule_gate_toggles_a_static_prevention_with_the_active_player() {
    let mut e = game();
    let mut rule = static_rule(vec![
        json!({"kind": "preventDamage", "objects": {"kind": "self"}}),
    ]);
    rule["condition"] = json!({
        "kind": "duringControllerTurn",
        "player": {"kind": "controllerOf", "object": {"kind": "self"}},
    });
    let naga = put(&mut e, 0, "naga", "Creature - Naga", vec![rule], None);
    let enemy = put(&mut e, 1, "enemy", "Creature - Bear", vec![], None);
    e.state.active_player = 0;
    e.deal_damage_amount_with_kind(permanent(&naga), 2, &enemy, false)
        .unwrap();
    assert_eq!(
        damage(&e, &naga),
        0,
        "prevented during its controller's turn"
    );
    e.state.active_player = 1;
    e.deal_damage_amount_with_kind(permanent(&naga), 1, &enemy, false)
        .unwrap();
    assert_eq!(damage(&e, &naga), 1, "dealt during another player's turn");
}

/// `All damage that would be dealt to you is dealt to enchanted creature
/// instead.` (Pariah, CR 614.9): damage to the aura's controller is dealt
/// to the enchanted creature; damage to another player is unchanged.
#[test]
fn static_redirection_deals_controller_damage_to_the_enchanted_creature() {
    let mut e = game();
    let creature = put(&mut e, 1, "enchanted", "Creature - Bear", vec![], None);
    let source = put(&mut e, 1, "attacker", "Creature - Wolf", vec![], None);
    put(
        &mut e,
        0,
        "pariah",
        "Enchantment - Aura",
        vec![static_rule(vec![json!({
            "kind": "redirectScopedDamage",
            "recipients": {"player": {"kind": "controllerOf", "object": {"kind": "self"}}},
            "to": {"kind": "attachedPermanent", "attachment": {"kind": "self"}},
        })])],
        Some(&creature),
    );
    e.deal_damage_amount_with_kind(player(0), 3, &source, false)
        .unwrap();
    assert_eq!(
        e.state.players[0].life, 20,
        "the aura's controller is dealt no damage"
    );
    assert_eq!(
        damage(&e, &creature),
        3,
        "the enchanted creature is dealt it instead"
    );
    e.deal_damage_amount_with_kind(player(1), 2, &source, true)
        .unwrap();
    assert_eq!(
        e.state.players[1].life, 18,
        "another player is not in scope"
    );
}

/// `All damage that would be dealt to you and other permanents you control
/// is dealt to this creature instead.` (Palisade Giant): both recipient
/// filters redirect, and damage already dealt to the creature stays.
#[test]
fn static_redirection_to_self_covers_each_recipient_filter() {
    let mut e = game();
    let controller = json!({"kind": "controllerOf", "object": {"kind": "self"}});
    let giant = put(
        &mut e,
        0,
        "giant",
        "Creature - Giant",
        vec![static_rule(vec![
            json!({
                "kind": "redirectScopedDamage",
                "recipients": {"player": controller.clone()},
                "to": {"kind": "self"},
            }),
            json!({
                "kind": "redirectScopedDamage",
                "recipients": {"objects": {
                    "kind": "permanents",
                    "where": {"kind": "cardTypeContains", "value": "Creature"},
                    "controller": controller,
                    "excludeSource": true,
                }},
                "to": {"kind": "self"},
            }),
        ])],
        None,
    );
    let ally = put(&mut e, 0, "ally", "Creature - Bear", vec![], None);
    let source = put(&mut e, 1, "attacker", "Creature - Wolf", vec![], None);
    e.deal_damage_amount_with_kind(permanent(&ally), 1, &source, false)
        .unwrap();
    e.deal_damage_amount_with_kind(player(0), 1, &source, false)
        .unwrap();
    e.deal_damage_amount_with_kind(permanent(&giant), 1, &source, false)
        .unwrap();
    assert_eq!(damage(&e, &ally), 0);
    assert_eq!(e.state.players[0].life, 20);
    assert_eq!(damage(&e, &giant), 3, "two redirected events and its own");
}

#[test]
fn malformed_static_redirections_are_not_supported() {
    for modifier in [
        json!({"kind": "redirectScopedDamage", "to": {"kind": "self"}}),
        json!({
            "kind": "redirectScopedDamage",
            "recipients": {"player": {"kind": "controllerOf", "object": {"kind": "self"}}},
            "to": {"kind": "permanents", "where": {"kind": "any"}},
        }),
    ] {
        assert!(
            !battlefield_static_rule_supported(&static_rule(vec![modifier.clone()])),
            "{modifier}"
        );
    }
}

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (!request.options.is_empty())
            .then_some(0)
            .ok_or_else(|| EngineError::new("damage-subject test decision has no option"))
    }
}

/// `If you control a creature, damage that would reduce your life total to
/// less than 1 reduces it to 1 instead.` (Worship, CR 614.1a): the floor
/// applies only while the rule's condition holds, and only to its
/// controller.
#[test]
fn life_floor_applies_only_while_its_condition_holds() {
    let mut e = game();
    let mut rule = static_rule(vec![json!({
        "kind": "damageLifeTotalFloor",
        "player": {"kind": "controllerOf", "object": {"kind": "self"}},
        "floor": 1,
    })]);
    rule["condition"] = json!({
        "kind": "controlsPermanent",
        "where": {"kind": "cardTypeContains", "value": "Creature"},
    });
    put(&mut e, 0, "worship", "Enchantment", vec![rule], None);
    let guard = put(&mut e, 0, "guard", "Creature - Bear", vec![], None);
    let enemy = put(&mut e, 1, "enemy", "Creature - Bear", vec![], None);
    e.state.players[0].life = 3;
    e.deal_damage_amount_with_kind(player(0), 5, &enemy, false)
        .unwrap();
    assert_eq!(e.state.players[0].life, 1, "reduced to the floor instead");
    e.deal_damage_amount_with_kind(player(0), 4, &enemy, true)
        .unwrap();
    assert_eq!(e.state.players[0].life, 1, "combat damage is floored too");
    e.deal_damage_amount_with_kind(player(1), 25, &guard, false)
        .unwrap();
    assert_eq!(e.state.players[1].life, -5, "another player has no floor");
    e.state.players[0]
        .battlefield
        .retain(|card| card.instance_id != guard);
    e.deal_damage_amount_with_kind(player(0), 2, &enemy, false)
        .unwrap();
    assert_eq!(
        e.state.players[0].life, -1,
        "without a creature the condition is false"
    );
}

/// A floor never raises a life total already below it.
#[test]
fn life_floor_keeps_a_total_already_below_it() {
    let mut e = game();
    put(
        &mut e,
        0,
        "wurm",
        "Creature - Wurm",
        vec![static_rule(vec![json!({
            "kind": "damageLifeTotalFloor",
            "player": {"kind": "controllerOf", "object": {"kind": "self"}},
            "floor": 7,
        })])],
        None,
    );
    let enemy = put(&mut e, 1, "enemy", "Creature - Bear", vec![], None);
    e.state.players[0].life = 5;
    e.deal_damage_amount_with_kind(player(0), 3, &enemy, false)
        .unwrap();
    assert_eq!(e.state.players[0].life, 5, "kept, not raised to 7");
}

/// `Combat damage that would be dealt by creatures you control can't be
/// prevented.` (Questing Beast, CR 615.12): only the stated kind from the
/// stated sources ignores a prevention.
#[test]
fn unpreventable_filter_reads_its_kind_and_source_slots() {
    let mut e = game();
    put(
        &mut e,
        0,
        "beast",
        "Creature - Beast",
        vec![static_rule(vec![json!({
            "kind": "unpreventableDamage",
            "damage": "combat",
            "sources": {
                "kind": "permanents",
                "controller": {"kind": "controllerOf", "object": {"kind": "self"}},
                "where": {"kind": "cardTypeContains", "value": "Creature"},
            },
        })])],
        None,
    );
    let ally = put(&mut e, 0, "ally", "Creature - Bear", vec![], None);
    let enemy = put(&mut e, 1, "enemy", "Creature - Bear", vec![], None);
    let warded = put(
        &mut e,
        1,
        "warded",
        "Creature - Wall",
        vec![static_rule(vec![
            json!({"kind": "preventDamage", "objects": {"kind": "self"}}),
        ])],
        None,
    );
    e.deal_damage_amount_with_kind(permanent(&warded), 2, &ally, true)
        .unwrap();
    assert_eq!(damage(&e, &warded), 2, "combat damage from an ally");
    e.deal_damage_amount_with_kind(permanent(&warded), 1, &ally, false)
        .unwrap();
    assert_eq!(
        damage(&e, &warded),
        2,
        "noncombat damage is still prevented"
    );
    e.deal_damage_amount_with_kind(permanent(&warded), 1, &enemy, true)
        .unwrap();
    assert_eq!(damage(&e, &warded), 2, "another controller's source");
}

/// `Damage can't be prevented.` (Leyline of Punishment): no source slot.
#[test]
fn unscoped_unpreventable_filter_applies_to_every_source() {
    let mut e = game();
    put(
        &mut e,
        1,
        "leyline",
        "Enchantment",
        vec![static_rule(vec![
            json!({"kind": "unpreventableDamage", "damage": "any"}),
        ])],
        None,
    );
    let enemy = put(&mut e, 1, "enemy", "Creature - Bear", vec![], None);
    let warded = put(
        &mut e,
        0,
        "warded",
        "Creature - Wall",
        vec![static_rule(vec![
            json!({"kind": "preventDamage", "objects": {"kind": "self"}}),
        ])],
        None,
    );
    e.deal_damage_amount_with_kind(permanent(&warded), 3, &enemy, false)
        .unwrap();
    assert_eq!(damage(&e, &warded), 3);
}

/// `Damage isn't removed from creatures your opponents control during
/// cleanup steps.` (Patient Zero, CR 514.2): marked damage on a creature in
/// scope stays through cleanup and the next untap step; other damage
/// wears off.
#[test]
fn cleanup_retention_keeps_damage_on_objects_in_scope() {
    let mut e = game();
    put(
        &mut e,
        0,
        "patient",
        "Creature - Zombie",
        vec![static_rule(vec![json!({
            "kind": "retainDamageDuringCleanup",
            "objects": {
                "kind": "permanents",
                "controller": {"kind": "opponentsOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}},
                "where": {"kind": "cardTypeContains", "value": "Creature"},
            },
        })])],
        None,
    );
    let ally = put(&mut e, 0, "ally", "Creature - Bear", vec![], None);
    let enemy = put(&mut e, 1, "enemy", "Creature - Bear", vec![], None);
    e.deal_damage_amount_with_kind(permanent(&enemy), 2, &ally, false)
        .unwrap();
    e.deal_damage_amount_with_kind(permanent(&ally), 1, &enemy, false)
        .unwrap();
    e.cleanup(&mut FirstOption).unwrap();
    assert_eq!(damage(&e, &enemy), 2, "retained on an opponent's creature");
    assert_eq!(damage(&e, &ally), 0, "removed outside the scope");
}

#[test]
fn damage_subject_modifiers_require_their_slots() {
    for (modifier, supported) in [
        (
            json!({"kind": "unpreventableDamage", "damage": "any"}),
            true,
        ),
        (
            json!({"kind": "unpreventableDamage", "damage": "ranged"}),
            false,
        ),
        (
            json!({"kind": "damageLifeTotalFloor", "player": {"kind": "controllerOf", "object": {"kind": "self"}}, "floor": 0}),
            false,
        ),
        (json!({"kind": "damageLifeTotalFloor", "floor": 1}), false),
        (json!({"kind": "retainDamageDuringCleanup"}), false),
    ] {
        assert_eq!(
            battlefield_static_rule_supported(&static_rule(vec![modifier.clone()])),
            supported,
            "{modifier}"
        );
    }
}
