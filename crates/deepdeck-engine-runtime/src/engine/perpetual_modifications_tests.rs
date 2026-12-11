//! Runtime proofs of perpetual modifications (Alchemy): a change recorded
//! on a card in any zone follows the card across zone changes, while the
//! battlefield-only effects of the same object end (CR 400.7).
use super::*;

struct NoChoices;

impl DecisionProvider for NoChoices {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new("perpetual changes require no decision"))
    }
}

fn definition(
    id: &str,
    type_line: &str,
    mana_cost: &str,
    stats: Option<(&str, &str)>,
) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id,
        "name": id,
        "typeLine": type_line,
        "manaCost": mana_cost,
        "power": stats.map(|(power, _)| power),
        "toughness": stats.map(|(_, toughness)| toughness),
    }))
    .expect("perpetual test definition is valid")
}

fn instance(id: &str, definition: CardDefinition) -> CardInstance {
    let mut instance = card_instance("player-0", &definition, 0);
    instance.instance_id = id.to_string();
    instance
}

fn engine() -> GameEngine {
    let filler = definition("perpetual-filler", "Basic Land - Forest", "", None);
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        2207,
    )
    .expect("perpetual test engine is valid")
}

/// The resolving ability of `source`, whose target `card-target` is `card`.
fn stack_targeting(source: CardInstance, card: &str, on_battlefield: bool) -> StackObject {
    let target = if on_battlefield {
        TargetRef::Permanent {
            instance_id: card.to_string(),
        }
    } else {
        TargetRef::Card {
            instance_id: card.to_string(),
        }
    };
    StackObject {
        id: "stack:perpetual".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(json!({ "kind": "activatedAbility" })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([("card-target".to_string(), target)]),
    }
}

fn resolve(engine: &mut GameEngine, effects: Value, stack: &StackObject) {
    for effect in effects.as_array().expect("effect list") {
        assert!(supports_effect(effect), "{effect:#}");
    }
    engine
        .execute_effects(
            &effects,
            stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut NoChoices,
        )
        .expect("perpetual change resolves");
}

fn chosen_card() -> Value {
    json!({ "kind": "chosenTarget", "id": "card-target" })
}

fn perpetual() -> Value {
    json!({ "kind": "perpetual" })
}

/// The departure reset of a card leaving its zone, then the perpetual hook
/// (`card_zone_transition::reset_movement_card`).
fn leave_zone(card: &mut CardInstance) {
    reset_after_leaving_battlefield(card);
    retain_after_zone_change(card).expect("perpetual changes are retained");
}

/// Real card (Kithkin Brinefarer / Feed the Bog shape): `+1/+1` applied to a
/// card in hand is the card's own; the cast card enters with it and keeps it
/// after a later zone change, and a battlefield-only `+1/+1` does not.
#[test]
fn stat_bonus_in_hand_survives_the_cast_and_later_zone_changes() {
    let mut engine = engine();
    let source = instance(
        "brinefarer",
        definition(
            "brinefarer",
            "Creature - Kithkin",
            "{1}{W}",
            Some(("2", "2")),
        ),
    );
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[0].hand.push(instance(
        "soldier",
        definition(
            "soldier",
            "Creature - Kithkin Soldier",
            "{W}",
            Some(("1", "1")),
        ),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    resolve(
        &mut engine,
        json!([{
            "kind": "modifyPowerToughness",
            "object": chosen_card(),
            "power": { "kind": "integer", "value": 1 },
            "toughness": { "kind": "integer", "value": 1 },
            "duration": perpetual(),
        }]),
        &stack_targeting(source, "soldier", false),
    );
    let in_hand = engine.state.players[0].hand[0].clone();
    assert_eq!(in_hand.definition.power.as_deref(), Some("2"));
    assert_eq!(in_hand.definition.toughness.as_deref(), Some("2"));

    // Cast and resolved: the card on the battlefield is the same card with
    // its own (perpetual) characteristics.
    let mut cast = engine.state.players[0].hand.remove(0);
    cast.power_modifier = 0;
    engine.state.players[0].battlefield.push(cast);
    let permanent = engine.state.players[0].battlefield.last().cloned().unwrap();
    assert_eq!(engine.current_power(&permanent), 2);
    assert_eq!(engine.current_toughness(&permanent), 2);

    // A battlefield-only bonus ends when it leaves; the perpetual one stays.
    let mut departing = engine.state.players[0].battlefield.pop().unwrap();
    departing.power_modifier = 3;
    leave_zone(&mut departing);
    assert_eq!(departing.power_modifier, 0);
    assert_eq!(departing.definition.power.as_deref(), Some("2"));
    assert_eq!(departing.definition.toughness.as_deref(), Some("2"));
    assert_eq!(stat_delta(&departing.definition), (1, 1));
}

/// Real card (Ethereal Grasp / Pearl Collector shape): a keyword granted
/// perpetually to a permanent is still the card's after a bounce, while a
/// grant until end of turn is not.
#[test]
fn perpetual_grant_survives_a_bounce_and_a_turn_grant_does_not() {
    let mut engine = engine();
    let source = instance(
        "collector",
        definition(
            "collector",
            "Creature - Merfolk",
            "{1}{W}",
            Some(("1", "1")),
        ),
    );
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[0].battlefield.push(instance(
        "knight",
        definition("knight", "Creature - Knight", "{2}{W}", Some(("2", "2"))),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    resolve(
        &mut engine,
        json!([{
            "kind": "grantKeyword",
            "object": chosen_card(),
            "keyword": "lifelink",
            "duration": perpetual(),
        }]),
        &stack_targeting(source, "knight", true),
    );
    let lifelink = |card: &CardInstance| {
        card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("lifelink")
        })
    };
    let permanent = engine.state.players[0].battlefield[1].clone();
    assert!(lifelink(&permanent));

    let mut bounced = engine.state.players[0].battlefield.remove(1);
    bounced.definition.printed_rules_mut().push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "flying" },
        "temporaryUntilTurn": 1,
    }));
    leave_zone(&mut bounced);
    assert!(lifelink(&bounced), "the perpetual grant follows the card");
    assert!(
        !bounced
            .definition
            .printed_rules()
            .iter()
            .any(|rule| { value_kind(&rule["ability"]) == Some("flying") }),
        "the turn grant ended with the object"
    );
    engine.state.players[0].hand.push(bounced);
    assert!(lifelink(&engine.state.players[0].hand[0]));
}

/// Real card (Guildpact Greenwalker): `incorporates {1}{G}` adds the
/// symbols to the mana cost of a card in hand, raising its mana value and
/// adding its color; it survives a later zone change.
#[test]
fn incorporate_raises_the_mana_value_and_colors_in_hand() {
    let mut engine = engine();
    let source = instance(
        "greenwalker",
        definition("greenwalker", "Creature - Elf", "{2}{G}", Some(("2", "2"))),
    );
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[0].hand.push(instance(
        "goblin",
        definition("goblin", "Creature - Goblin", "{2}{R}", Some(("2", "1"))),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert_eq!(
        mana_cost_mana_amount(&engine.state.players[0].hand[0].definition.mana_cost),
        3
    );

    resolve(
        &mut engine,
        json!([
            {
                "kind": "incorporateManaCost",
                "object": chosen_card(),
                "manaCost": "{1}{G}",
                "duration": perpetual(),
            },
            {
                "kind": "modifyPowerToughness",
                "object": chosen_card(),
                "power": { "kind": "integer", "value": 4 },
                "toughness": { "kind": "integer", "value": 4 },
                "duration": perpetual(),
            },
        ]),
        &stack_targeting(source, "goblin", false),
    );
    let mut card = engine.state.players[0].hand[0].clone();
    assert_eq!(mana_cost_mana_amount(&card.definition.mana_cost), 5);
    assert_eq!(card.definition.mana_cost, "{3}{R}{G}");
    assert!(card_color_symbols(&card.definition).contains("G"));
    assert_eq!(card.definition.power.as_deref(), Some("6"));

    leave_zone(&mut card);
    assert_eq!(card.definition.mana_cost, "{3}{R}{G}");
    assert_eq!(card.definition.toughness.as_deref(), Some("5"));
}

/// Layer order (CR 613.4): a later base set of another effect replaces the
/// card's base but keeps the perpetual layer-7c delta; a perpetual base set
/// is applied before the perpetual deltas whatever their order.
#[test]
fn perpetual_base_set_and_deltas_apply_in_layer_order() {
    let mut card = instance(
        "bear",
        definition("bear", "Creature - Bear", "{1}{G}", Some(("2", "2"))),
    );
    let delta = json!({ "kind": "modifyPowerToughness", "power": 1, "toughness": 0 });
    let base = json!({ "kind": "setBasePowerToughness", "power": 5, "toughness": 5 });
    apply_to_card(&mut card, &delta).expect("delta applies");
    apply_to_card(&mut card, &base).expect("base set applies");
    assert_eq!(card.definition.power.as_deref(), Some("6"));
    assert_eq!(card.definition.toughness.as_deref(), Some("5"));
    assert_eq!(stat_delta(&card.definition), (1, 0));
}

/// Near-misses: a perpetual change the runtime cannot keep is refused
/// before execution, never applied to the battlefield object only.
#[test]
fn unsupported_perpetual_changes_are_refused() {
    for effect in [
        // A card type outside the card types a perpetual change writes.
        json!({
            "kind": "setCardTypes", "object": chosen_card(),
            "cardTypes": ["Instant"], "duration": perpetual(),
        }),
        // An added type that does not keep the card's other types.
        json!({
            "kind": "addCardType", "object": chosen_card(),
            "cardType": "Artifact", "duration": perpetual(),
        }),
        // A subtype replacement, not an addition.
        json!({
            "kind": "modifySubtypeSet", "object": chosen_card(), "subtypeClass": "creature",
            "mode": "replace", "subtypes": ["Goat"], "duration": perpetual(),
        }),
        json!({
            "kind": "grantKeyword", "object": { "kind": "targetPlayer", "id": "p" },
            "keyword": "lifelink", "duration": perpetual(),
        }),
        json!({
            "kind": "incorporateManaCost", "object": chosen_card(),
            "manaCost": "{X}", "duration": perpetual(),
        }),
    ] {
        assert!(routes_effect(&effect));
        assert!(!supports_effect(&effect), "{effect:#}");
    }
    let mut star = instance(
        "goyf",
        definition("goyf", "Creature - Lhurgoyf", "{1}{G}", Some(("*", "1+*"))),
    );
    let delta = json!({ "kind": "modifyPowerToughness", "power": 1, "toughness": 1 });
    assert!(apply_to_card(&mut star, &delta).is_err());
}

/// Real card (Kami of Transmutation shape): `each permanent card in your
/// hand perpetually becomes an artifact in addition to its other types`
/// rewrites the card's type line in hand; the card keeps it when it is
/// cast, leaves the battlefield and returns to hand (CR 205.1b).
#[test]
fn perpetual_type_addition_follows_the_card_across_zones() {
    let mut engine = engine();
    let source = instance(
        "kami",
        definition("kami", "Creature - Spirit", "{2}{U}", Some(("2", "2"))),
    );
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[0].hand.push(instance(
        "bear",
        definition(
            "bear",
            "Legendary Creature - Bear",
            "{1}{G}",
            Some(("2", "2")),
        ),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    resolve(
        &mut engine,
        json!([{
            "kind": "addCardType",
            "object": chosen_card(),
            "cardType": "Artifact",
            "retainExistingTypes": true,
            "duration": perpetual(),
        }]),
        &stack_targeting(source, "bear", false),
    );
    let in_hand = engine.state.players[0].hand[0].clone();
    assert!(has_card_type(&in_hand.definition, "Artifact"));
    assert!(has_card_type(&in_hand.definition, "Creature"));
    assert!(type_line_contains(
        &in_hand.definition.type_line,
        "Legendary"
    ));
    assert!(has_card_subtype(&in_hand.definition, "Bear"));

    let mut cast = engine.state.players[0].hand.remove(0);
    leave_zone(&mut cast);
    assert!(
        has_card_type(&cast.definition, "Artifact"),
        "kept on the stack"
    );
    engine.state.players[0].battlefield.push(cast);
    let mut departing = engine.state.players[0].battlefield.pop().unwrap();
    leave_zone(&mut departing);
    assert!(has_card_type(&departing.definition, "Artifact"));
    assert!(has_card_type(&departing.definition, "Creature"));
}

/// Real card (Pep, Raucous Raider / Turbocharged Escape shapes): a set of
/// card types replaces the card's card types and keeps its supertypes; a
/// later addition still adds (CR 205.1a, 613.7).
#[test]
fn perpetual_type_set_replaces_card_types_in_timestamp_order() {
    let mut card = instance(
        "ogre",
        definition(
            "ogre",
            "Legendary Creature - Ogre",
            "{2}{R}",
            Some(("3", "3")),
        ),
    );
    apply_to_card(
        &mut card,
        &json!({ "kind": "setCardTypes", "cardTypes": ["Artifact"] }),
    )
    .expect("the type set applies");
    assert!(has_card_type(&card.definition, "Artifact"));
    assert!(!has_card_type(&card.definition, "Creature"));
    assert!(type_line_contains(&card.definition.type_line, "Legendary"));
    apply_to_card(
        &mut card,
        &json!({ "kind": "addCardType", "cardType": "Creature" }),
    )
    .expect("the later addition applies");
    assert!(has_card_type(&card.definition, "Artifact"));
    assert!(has_card_type(&card.definition, "Creature"));
    let mut moved = card.clone();
    leave_zone(&mut moved);
    assert_eq!(moved.definition.type_line, card.definition.type_line);
}

/// Real card (The Grand Goatnapper shape): `perpetually becomes a Goat in
/// addition to its other types` adds the creature subtype.
#[test]
fn perpetual_subtype_addition_keeps_the_other_subtypes() {
    let mut engine = engine();
    let source = instance(
        "goatnapper",
        definition(
            "goatnapper",
            "Creature - Goblin Rogue",
            "{2}{R}",
            Some(("2", "2")),
        ),
    );
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[0].battlefield.push(instance(
        "knight",
        definition(
            "knight",
            "Creature - Human Knight",
            "{1}{W}",
            Some(("2", "2")),
        ),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    resolve(
        &mut engine,
        json!([{
            "kind": "modifySubtypeSet",
            "object": chosen_card(),
            "subtypeClass": "creature",
            "mode": "add",
            "subtypes": ["Goat"],
            "duration": perpetual(),
        }]),
        &stack_targeting(source, "knight", true),
    );
    let mut knight = engine.state.players[0].battlefield.remove(1);
    assert!(has_card_subtype(&knight.definition, "Goat"));
    assert!(has_card_subtype(&knight.definition, "Knight"));
    leave_zone(&mut knight);
    assert!(
        has_card_subtype(&knight.definition, "Goat"),
        "it follows the card"
    );
}

/// Real card (Patriar's Humiliation / Resolute Rejection shape): `target
/// creature perpetually loses all abilities` removes its abilities in every
/// zone; a perpetual grant after the loss is kept (CR 613.7).
#[test]
fn perpetual_ability_loss_removes_abilities_and_keeps_later_grants() {
    let mut card = instance(
        "drake",
        definition("drake", "Creature - Drake", "{1}{U}", Some(("2", "2"))),
    );
    let flying = json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "flying" },
    });
    card.definition.printed_rules_mut().push(flying.clone());
    if let Some(printed) = card.printed_definition.as_mut() {
        printed.printed_rules_mut().push(flying.clone());
    }
    apply_to_card(
        &mut card,
        &json!({ "kind": "grantKeyword", "rule": {
            "kind": "keywordAbility", "source": { "kind": "self" },
            "ability": { "kind": "lifelink" },
        } }),
    )
    .expect("the earlier grant applies");
    apply_to_card(&mut card, &json!({ "kind": "loseAllAbilities" })).expect("the loss applies");
    let has = |card: &CardInstance, keyword: &str| {
        card.definition
            .printed_rules()
            .iter()
            .any(|rule| value_kind(&rule["ability"]) == Some(keyword))
    };
    assert!(!has(&card, "flying"));
    assert!(
        !has(&card, "lifelink"),
        "an earlier perpetual grant is lost too"
    );
    apply_to_card(
        &mut card,
        &json!({ "kind": "grantKeyword", "rule": {
            "kind": "keywordAbility", "source": { "kind": "self" },
            "ability": { "kind": "haste" },
        } }),
    )
    .expect("the later grant applies");
    leave_zone(&mut card);
    assert!(!has(&card, "flying"), "the loss follows the card");
    assert!(has(&card, "haste"), "the later grant is kept");
    assert_eq!(
        card.definition.power.as_deref(),
        Some("2"),
        "stats are not abilities"
    );
}

/// Real card (Mardu Thunderkite shape): `your choice of menace, lifelink,
/// or haste` grants the keyword chosen while the effect resolved; a missing
/// choice is an error, never a skipped grant.
#[test]
fn perpetual_chosen_keyword_grants_the_resolved_choice() {
    let effect = json!({
        "kind": "grantKeyword",
        "object": chosen_card(),
        "keyword": {
            "kind": "chosenOption",
            "decisionId": "keywordChoice",
            "options": ["menace", "lifelink", "haste"],
        },
        "duration": perpetual(),
    });
    assert!(supports_effect(&effect));
    let engine = engine();
    let source = instance(
        "thunderkite",
        definition(
            "thunderkite",
            "Creature - Dragon",
            "{3}{R}",
            Some(("3", "3")),
        ),
    );
    let stack = stack_targeting(source, "knight", true);
    let chosen = engine
        .resolved_perpetual_change(
            &effect,
            &stack,
            &BTreeMap::new(),
            &BTreeMap::from([("keywordChoice".to_string(), json!("lifelink"))]),
        )
        .expect("the chosen keyword resolves");
    assert_eq!(chosen["rule"]["ability"]["kind"], "lifelink");
    assert!(
        engine
            .resolved_perpetual_change(&effect, &stack, &BTreeMap::new(), &BTreeMap::new())
            .is_err()
    );
}
