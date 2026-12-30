//! Replacement vocabulary at runtime (CR 614.1a, 616.1, 611.2a): the
//! generalized graveyard-destination replacement (dying, destinations other
//! than exile, its reflexive ability), the effect-created replacements over
//! the objects a spell damaged, and effect-created quantity replacements
//! ordered with the static ones by the affected player.
use super::super::quantity_replacement::{QuantityEvent, QuantityOrigin, QuantityRecipient};
use super::*;

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn battlefield_static(modifier: Value) -> Value {
    json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [modifier],
    })
}

/// `If a creature an opponent controls would die, exile it instead.`
fn opponent_creature_dies_exiled() -> Value {
    json!({
        "kind": "replaceGraveyardDestination",
        "graveyardOwners": { "kind": "eachPlayer" },
        "to": { "kind": "exile" },
        "permanentWhere": { "kind": "cardTypeContains", "value": "Creature" },
        "controller": { "kind": "opponentsOf", "player": controller() },
        "from": { "kind": "battlefield" },
    })
}

fn install_source(engine: &mut GameEngine, id: &str, modifier: Value) {
    let mut definition = test_definition(id, "Creature");
    definition.rules = vec![battlefield_static(modifier)];
    assert!(rule_is_executable(&definition.rules[0]), "{id}");
    engine.state.players[0]
        .battlefield
        .push(test_instance(id, definition, "player-0"));
    admit(engine);
}

/// Fixture permanents enter through the same incarnation admission a real
/// zone change performs, so later moves can resolve their identity.
fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn creature(engine: &mut GameEngine, player: usize, id: &str) {
    let owner = format!("player-{player}");
    engine.state.players[player].battlefield.push(test_instance(
        id,
        test_definition(id, "Creature"),
        &owner,
    ));
    admit(engine);
}

fn in_zone(engine: &GameEngine, player: usize, zone: &str, id: &str) -> bool {
    let player = &engine.state.players[player];
    let cards = match zone {
        "exile" => &player.exile,
        "graveyard" => &player.graveyard,
        "hand" => &player.hand,
        "library" => &player.library,
        _ => &player.battlefield,
    };
    cards.iter().any(|card| card.instance_id == id)
}

fn died(engine: &GameEngine, id: &str) -> bool {
    engine
        .state
        .events
        .iter()
        .any(|event| event.kind == "permanentDied" && event.card_instance_id.as_deref() == Some(id))
}

#[test]
fn an_opponents_dying_creature_is_exiled_and_does_not_die() {
    let mut engine = test_engine(2);
    install_source(&mut engine, "liesa", opponent_creature_dies_exiled());
    creature(&mut engine, 1, "theirs");
    creature(&mut engine, 0, "mine");
    engine
        .move_permanent_to_graveyard("theirs", "destroyed")
        .expect("the opponent's creature would die");
    engine
        .move_permanent_to_graveyard("mine", "destroyed")
        .expect("the controller's creature dies");
    assert!(in_zone(&engine, 1, "exile", "theirs"));
    assert!(!died(&engine, "theirs"), "an exile-instead is no death");
    assert!(in_zone(&engine, 0, "graveyard", "mine"));
    assert!(died(&engine, "mine"));
}

#[test]
fn regeneration_prevents_the_destruction_an_exile_instead_would_follow() {
    let mut engine = test_engine(2);
    install_source(&mut engine, "liesa", opponent_creature_dies_exiled());
    creature(&mut engine, 1, "regenerating");
    engine.install_regeneration_shield("regenerating");
    engine
        .move_permanent_to_graveyard("regenerating", "destroyed")
        .expect("destruction is replaced by regeneration");
    assert!(
        in_zone(&engine, 1, "battlefield", "regenerating"),
        "regeneration replaces the destruction itself (CR 701.19a)"
    );
    // Without a shield the destruction happens and its zone change is
    // replaced: the permanent is exiled, destroyed but not dead.
    engine
        .move_permanent_to_graveyard("regenerating", "destroyed")
        .expect("the second destruction is not regenerated");
    assert!(in_zone(&engine, 1, "exile", "regenerating"));
    assert!(!died(&engine, "regenerating"));
}

#[test]
fn a_source_replacement_moves_the_source_to_its_owners_library() {
    for (position, expected) in [("top", true), ("bottom", false)] {
        let mut engine = test_engine(2);
        install_source(
            &mut engine,
            "gravebane",
            json!({
                "kind": "replaceGraveyardDestination",
                "graveyardOwners": { "kind": "eachPlayer" },
                "object": { "kind": "self" },
                "from": { "kind": "battlefield" },
                "to": { "kind": "ownerLibrary", "position": position },
            }),
        );
        engine
            .move_permanent_to_graveyard("gravebane", "destroyed")
            .expect("the source would die");
        let library = &engine.state.players[0].library;
        let on_top = library
            .last()
            .is_some_and(|card| card.instance_id == "gravebane");
        let on_bottom = library
            .first()
            .is_some_and(|card| card.instance_id == "gravebane");
        assert_eq!(on_top, expected, "{position}");
        assert_eq!(on_bottom, !expected, "{position}");
        assert!(!died(&engine, "gravebane"));
    }
}

#[test]
fn the_reflexive_ability_triggers_when_the_replacement_applies() {
    let mut engine = test_engine(2);
    let mut modifier = opponent_creature_dies_exiled();
    modifier["onReplaced"] = json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "reflexiveTriggerCreated", "object": { "kind": "self" } },
        "effects": [{
            "kind": "drawCards",
            "player": controller(),
            "count": { "kind": "integer", "value": 1 },
        }],
    });
    install_source(&mut engine, "head-of-the-hunt", modifier);
    creature(&mut engine, 0, "mine");
    engine
        .move_permanent_to_graveyard("mine", "destroyed")
        .expect("the controller's own creature dies");
    assert!(
        engine.state.stack.is_empty(),
        "no replacement, no reflexive"
    );
    creature(&mut engine, 1, "theirs");
    engine
        .move_permanent_to_graveyard("theirs", "destroyed")
        .expect("the opponent's creature is exiled");
    assert_eq!(engine.state.stack.len(), 1, "When you do, ... triggered");
}

fn spell_stack(effects: Value) -> StackObject {
    StackObject {
        id: "stack:anger".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("anger", test_definition("anger", "Sorcery"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": effects,
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// `If a creature dealt damage this way would die this turn, exile it
/// instead.` follows only the permanents the resolving spell damaged.
#[test]
fn damaged_this_way_exiles_only_the_creatures_the_spell_damaged() {
    let mut engine = test_engine(2);
    creature(&mut engine, 1, "damaged");
    creature(&mut engine, 1, "spared");
    // An earlier, unrelated source's damage does not count.
    engine.record_event(
        "damageDealt",
        None,
        Some("spared".to_string()),
        json!({ "amount": 2, "source": "some-other-source", "combat": false }),
    );
    engine.record_event(
        "damageDealt",
        None,
        Some("damaged".to_string()),
        json!({ "amount": 3, "source": "anger", "combat": false }),
    );
    let effects = json!([{
        "kind": "installGraveyardDestinationReplacement",
        "replacement": {
            "kind": "replaceGraveyardDestination",
            "graveyardOwners": { "kind": "eachPlayer" },
            "to": { "kind": "exile" },
            "permanentWhere": { "kind": "cardTypeContains", "value": "Creature" },
            "from": { "kind": "battlefield" },
        },
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "objects": { "kind": "damagedThisResolution" },
    }]);
    assert!(rule_is_executable(&json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": effects,
    })));
    let stack = spell_stack(effects.clone());
    execute_effects_at_resolution_start(
        &mut engine,
        &effects,
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the replacement is created");
    for id in ["damaged", "spared"] {
        engine
            .move_permanent_to_graveyard(id, "lethalDamage")
            .expect("the creature dies");
    }
    assert!(in_zone(&engine, 1, "exile", "damaged"));
    assert!(in_zone(&engine, 1, "graveyard", "spared"));
    // It lasts this turn only (CR 611.2a).
    engine.state.turn_number += 1;
    creature(&mut engine, 1, "later");
    engine.record_event(
        "damageDealt",
        None,
        Some("later".to_string()),
        json!({ "amount": 3, "source": "anger", "combat": false }),
    );
    engine
        .move_permanent_to_graveyard("later", "lethalDamage")
        .expect("the creature dies next turn");
    assert!(in_zone(&engine, 1, "graveyard", "later"));
}

/// Records each replacement-order request and picks the option whose source
/// is listed first.
struct PickInOrder {
    preferred: Vec<String>,
    requests: usize,
}
impl DecisionProvider for PickInOrder {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        assert_eq!(request.kind, DecisionKind::ReplacementChoice);
        assert_eq!(request.player_id, "player-0", "the affected player orders");
        self.requests += 1;
        for preferred in &self.preferred {
            if let Some(index) = request
                .options
                .iter()
                .position(|option| option.card_instance_id.as_deref() == Some(preferred))
            {
                return Ok(index);
            }
        }
        Ok(0)
    }
}

fn token_program(quantity: Value) -> Value {
    json!({
        "kind": "replaceEventQuantity",
        "event": {
            "kind": "tokenCreation",
            "origin": "any",
            "minimum": 1,
            "player": controller(),
        },
        "quantity": quantity,
    })
}

/// A static doubler and a Kaya-style created doubler (`Until end of turn,
/// if one or more tokens would be created under your control, twice that
/// many ...`) plus an additive one: the affected player orders them and the
/// result follows that order (CR 616.1).
#[test]
fn created_and_static_token_replacements_apply_in_the_affected_players_order() {
    let double = json!({
        "kind": "multiply",
        "left": { "kind": "integer", "value": 2 },
        "right": { "kind": "eventQuantity" },
    });
    let plus_one = json!({
        "kind": "add",
        "left": { "kind": "eventQuantity" },
        "right": { "kind": "integer", "value": 1 },
    });
    let mut results = Vec::new();
    for preferred in [["plus-one", "kaya"], ["kaya", "plus-one"]] {
        let mut engine = test_engine(2);
        install_source(&mut engine, "plus-one", token_program(plus_one.clone()));
        let kaya = test_instance(
            "kaya",
            test_definition("kaya", "Legendary Planeswalker \u{2014} Kaya"),
            "player-0",
        );
        engine.state.players[0].battlefield.push(kaya.clone());
        let effect = json!({
            "kind": "installQuantityReplacement",
            "program": token_program(double.clone()),
            "duration": { "kind": "untilEndOfCurrentTurn" },
        });
        let mut stack = spell_stack(json!([effect.clone()]));
        stack.card = kaya;
        engine.install_created_quantity_replacement(&effect, &stack);
        let token = test_definition("token", "Token Creature \u{2014} Spirit");
        let mut provider = PickInOrder {
            preferred: preferred.iter().map(|id| id.to_string()).collect(),
            requests: 0,
        };
        let resolution = engine
            .resolve_quantity_event(
                QuantityEvent {
                    amount: 1,
                    origin: QuantityOrigin::Effect,
                    performer: None,
                    recipient: QuantityRecipient::Token {
                        controller: "player-0",
                        definition: &token,
                    },
                },
                &mut provider,
            )
            .expect("both replacements apply");
        assert_eq!(
            provider.requests, 1,
            "one ordering choice for two proposals"
        );
        results.push(resolution.amount);
    }
    // (1 + 1) * 2 = 4 when the addition applies first; 1 * 2 + 1 = 3 otherwise.
    assert_eq!(results, vec![4, 3]);
}

/// `{3}{R}, {T}: If a source you control would deal damage to an opponent
/// this turn, it deals double that damage to that player instead.`: the
/// created program reads its controller's relations and lasts this turn.
#[test]
fn a_created_damage_doubler_applies_to_its_controllers_sources_this_turn() {
    use super::super::damage_replacement::DamageEventView;
    use super::super::quantity_replacement::OptionalQuantityProvider;
    let mut engine = test_engine(2);
    creature(&mut engine, 0, "goliath");
    creature(&mut engine, 0, "attacker");
    creature(&mut engine, 1, "their-attacker");
    let effect = json!({
        "kind": "installDamageReplacement",
        "program": {
            "kind": "replaceDamage",
            "event": {
                "damage": "any",
                "source": { "kind": "objects", "controller": controller() },
                "recipients": [{
                    "kind": "player",
                    "player": { "kind": "opponentsOf", "player": controller() },
                }],
            },
            "replacement": {
                "kind": "modifyAmount",
                "quantity": {
                    "kind": "multiply",
                    "left": { "kind": "integer", "value": 2 },
                    "right": { "kind": "eventQuantity" },
                },
            },
        },
        "duration": { "kind": "untilEndOfCurrentTurn" },
    });
    assert!(super::super::damage_replacement::created_damage_replacement_supported(&effect));
    let mut stack = spell_stack(json!([effect.clone()]));
    stack.card = engine.state.players[0].battlefield[0].clone();
    engine.install_created_damage_replacement(&effect, &stack);
    let amount = |engine: &GameEngine, source: &str, controller: &str, player: &str| {
        let source_card = engine
            .permanent_position(source)
            .map(|(p, i)| engine.state.players[p].battlefield[i].clone());
        let target = TargetRef::Player {
            player_id: player.to_string(),
        };
        engine
            .apply_damage_replacements(
                &DamageEventView {
                    target: &target,
                    source_id: source,
                    source_card: source_card.as_ref(),
                    source_controller: Some(controller),
                    source_is_spell: false,
                    combat: false,
                },
                3,
                true,
                Vec::new(),
                &mut OptionalQuantityProvider(None),
            )
            .expect("one program at most applies")
            .amount
    };
    assert_eq!(amount(&engine, "attacker", "player-0", "player-1"), 6);
    assert_eq!(
        amount(&engine, "their-attacker", "player-1", "player-0"),
        3,
        "an opponent's source is not the controller's"
    );
    assert_eq!(
        amount(&engine, "attacker", "player-0", "player-0"),
        3,
        "the controller is not an opponent"
    );
    engine.state.turn_number += 1;
    assert_eq!(
        amount(&engine, "attacker", "player-0", "player-1"),
        3,
        "the created replacement lasted this turn only"
    );
}

/// Chooses the replacement of `preferred` and records who was asked.
struct ChooseSource {
    preferred: String,
    asked: Vec<String>,
}
impl DecisionProvider for ChooseSource {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        assert_eq!(request.kind, DecisionKind::ReplacementChoice);
        self.asked.push(request.player_id.clone());
        request
            .options
            .iter()
            .position(|option| option.card_instance_id.as_deref() == Some(&self.preferred))
            .ok_or_else(|| EngineError::new("preferred replacement is not offered"))
    }
}

/// `If THIS would be put into a graveyard from anywhere, reveal THIS and
/// shuffle it into its owner's library instead.`
fn shuffles_itself_from_anywhere() -> Value {
    battlefield_static(json!({
        "kind": "replaceGraveyardDestination",
        "graveyardOwners": { "kind": "eachPlayer" },
        "object": { "kind": "self" },
        "from": { "kind": "anyZone" },
        "to": { "kind": "ownerLibrary", "position": "shuffle", "revealed": true },
    }))
}

/// `If a card or token would be put into a graveyard from anywhere, exile
/// it instead.`
fn every_graveyard_exiled() -> Value {
    json!({
        "kind": "replaceGraveyardDestination",
        "graveyardOwners": { "kind": "eachPlayer" },
        "to": { "kind": "exile" },
        "from": { "kind": "anyZone" },
    })
}

fn colossus(owner: &str) -> CardInstance {
    let mut definition = test_definition("colossus", "Artifact Creature");
    definition.rules = vec![shuffles_itself_from_anywhere()];
    assert!(rule_is_executable(&definition.rules[0]));
    test_instance("colossus", definition, owner)
}

/// A dying permanent under two replacements with different outcomes (exile
/// and a shuffle into its owner's library): its controller chooses which
/// applies (CR 616.1), and without a chooser the engine refuses instead of
/// picking one.
#[test]
fn the_controller_of_a_dying_permanent_orders_different_graveyard_replacements() {
    for preferred in ["colossus", "peace"] {
        let mut engine = test_engine(2);
        install_source(&mut engine, "peace", every_graveyard_exiled());
        engine.state.players[1]
            .battlefield
            .push(colossus("player-1"));
        admit(&mut engine);
        let stack = spell_stack(json!([]));
        let refused = engine
            .destroy_permanent_collection_from_stack(vec!["colossus".to_string()], false, &stack)
            .expect_err("no chooser: an explicit refusal, not an arbitrary order");
        assert!(
            refused
                .to_string()
                .contains("requires an explicit decision provider"),
            "{refused:?}"
        );
        assert!(in_zone(&engine, 1, "battlefield", "colossus"));
        let mut chooser = ChooseSource {
            preferred: preferred.to_string(),
            asked: Vec::new(),
        };
        engine
            .destroy_permanent_collection_from_stack_with(
                vec!["colossus".to_string()],
                false,
                &stack,
                Some(&mut chooser),
            )
            .expect("the controller orders the replacements");
        assert_eq!(chooser.asked, vec!["player-1".to_string()]);
        assert_eq!(
            in_zone(&engine, 1, "library", "colossus"),
            preferred == "colossus"
        );
        assert_eq!(
            in_zone(&engine, 1, "exile", "colossus"),
            preferred == "peace"
        );
        assert!(!died(&engine, "colossus"));
    }
}

/// A milled card under its own shuffle replacement and an opponent's exile
/// replacement: its owner chooses (CR 616.1) instead of the first proposal.
#[test]
fn the_owner_of_a_milled_card_orders_different_graveyard_replacements() {
    for preferred in ["colossus", "leyline"] {
        let mut engine = test_engine(2);
        install_source(
            &mut engine,
            "leyline",
            json!({
                "kind": "replaceGraveyardDestination",
                "graveyardOwners": { "kind": "opponentsOf", "player": controller() },
                "to": { "kind": "exile" },
                "where": { "kind": "not", "operand": { "kind": "isToken" } },
                "from": { "kind": "anyZone" },
            }),
        );
        engine.state.players[1].library = vec![colossus("player-1")];
        admit(&mut engine);
        let refused = engine
            .mill_cards("player-1", 1, Some("player-0"))
            .expect_err("no chooser: an explicit refusal, not the first proposal");
        assert!(
            refused
                .to_string()
                .contains("requires an explicit decision provider"),
            "{refused:?}"
        );
        assert!(in_zone(&engine, 1, "library", "colossus"));
        let mut chooser = ChooseSource {
            preferred: preferred.to_string(),
            asked: Vec::new(),
        };
        engine
            .mill_cards_with("player-1", 1, Some("player-0"), Some(&mut chooser))
            .expect("the owner orders the replacements");
        assert_eq!(chooser.asked, vec!["player-1".to_string()]);
        assert_eq!(
            in_zone(&engine, 1, "library", "colossus"),
            preferred == "colossus"
        );
        assert_eq!(
            in_zone(&engine, 1, "exile", "colossus"),
            preferred == "leyline"
        );
    }
}

/// `If a card would be put into your graveyard from anywhere this turn,
/// exile that card instead.` follows cards only: a dying token is no card
/// (CR 108.2), so it still dies and its dies trigger fires.
#[test]
fn a_created_card_replacement_from_anywhere_lets_tokens_die() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Will".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{2}{B}".to_string()),
        oracle_text: Some(
            "If a card would be put into your graveyard from anywhere this turn, exile that card instead."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{parsed:?}");
    let rule = parsed.abilities[0].rule.clone().expect("a spell ability");
    assert!(rule_is_executable(&rule));
    let effects = rule["effects"].clone();
    let mut engine = test_engine(2);
    let mut token = test_definition("spirit", "Token Creature - Spirit");
    token.is_token = true;
    engine.state.players[0]
        .battlefield
        .push(test_instance("spirit", token, "player-0"));
    creature(&mut engine, 0, "bear");
    let stack = spell_stack(effects.clone());
    execute_effects_at_resolution_start(
        &mut engine,
        &effects,
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the replacement is created");
    for id in ["spirit", "bear"] {
        engine
            .move_permanent_to_graveyard(id, "destroyed")
            .expect("the permanent would die");
    }
    assert!(died(&engine, "spirit"), "the token is not a card: it dies");
    assert!(!in_zone(&engine, 0, "exile", "spirit"));
    assert!(in_zone(&engine, 0, "exile", "bear"), "a card is exiled");
    assert!(!died(&engine, "bear"));
}

/// `If a card would be put into an opponent's graveyard from anywhere,
/// instead exile it with a void counter on it.`, as Oracle text prints it.
fn void_exile() -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Walker".to_string(),
        type_line: "Creature - Rogue".to_string(),
        mana_cost: Some("{B}{B}".to_string()),
        oracle_text: Some(
            "If a card would be put into an opponent's graveyard from anywhere, instead exile it with a void counter on it."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{parsed:?}");
    let rule = parsed.abilities[0].rule.clone().expect("a static ability");
    rule["modifiers"][0].clone()
}

fn void_counters(engine: &GameEngine, player: usize, id: &str) -> Option<i32> {
    engine.state.players[player]
        .exile
        .iter()
        .find(|card| card.instance_id == id)
        .map(|card| card.counters.get("void").copied().unwrap_or(0))
}

/// Two identical replacements of one move produce the same event whichever
/// applies (CR 616.1): no path asks a question, with or without a chooser,
/// and only one of them applies (CR 614.5).
#[test]
fn two_identical_void_exiles_need_no_choice() {
    let mut engine = test_engine(2);
    install_source(&mut engine, "first-walker", void_exile());
    install_source(&mut engine, "second-walker", void_exile());
    for id in ["destroyed", "sacrificed", "lethal"] {
        creature(&mut engine, 1, id);
    }
    engine.state.players[1].library = vec![test_instance(
        "milled",
        test_definition("milled", "Instant"),
        "player-1",
    )];
    engine.state.players[1].hand = vec![test_instance(
        "discarded",
        test_definition("discarded", "Instant"),
        "player-1",
    )];
    engine.state.players[1]
        .battlefield
        .iter_mut()
        .find(|card| card.instance_id == "lethal")
        .expect("the damaged creature")
        .damage_marked = 99;
    admit(&mut engine);
    engine
        .move_permanent_to_graveyard("destroyed", "destroyed")
        .expect("a destruction");
    engine
        .move_permanent_to_graveyard("sacrificed", "sacrificed")
        .expect("a sacrifice");
    engine
        .mill_cards("player-1", 1, Some("player-0"))
        .expect("a mill");
    engine
        .discard_card_as_cost("player-1", "discarded")
        .expect("a discard");
    engine
        .check_state_based_actions_with_provider(None)
        .expect("a lethal damage state-based action");
    for id in ["destroyed", "sacrificed", "milled", "discarded", "lethal"] {
        assert_eq!(void_counters(&engine, 1, id), Some(1), "{id}");
    }
}

/// Chooses the replacement of `preferred` and records each question.
struct OrderedOutcomes {
    preferred: &'static str,
    asked: Vec<(String, usize)>,
}
impl DecisionProvider for OrderedOutcomes {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        assert_eq!(request.kind, DecisionKind::ReplacementChoice);
        self.asked
            .push((request.player_id.clone(), request.options.len()));
        request
            .options
            .iter()
            .position(|option| option.card_instance_id.as_deref() == Some(self.preferred))
            .ok_or_else(|| EngineError::new("preferred replacement is not offered"))
    }
}

/// An exile with a void counter and an exile without one are different
/// events: the affected player chooses (CR 616.1), once per outcome and not
/// once per source, when a state-based action, a counter or an effect's
/// sacrifice moves the card.
#[test]
fn different_exiles_are_chosen_by_the_affected_player_on_every_path() {
    for (preferred, expected) in [("first-walker", Some(1)), ("leyline", Some(0))] {
        let mut engine = test_engine(2);
        install_source(&mut engine, "first-walker", void_exile());
        install_source(&mut engine, "second-walker", void_exile());
        install_source(&mut engine, "leyline", every_graveyard_exiled());
        for id in ["lethal", "sacrificed"] {
            creature(&mut engine, 1, id);
        }
        admit(&mut engine);
        let mut chooser = OrderedOutcomes {
            preferred,
            asked: Vec::new(),
        };
        engine
            .sacrifice_permanent_for_effect_with(
                "sacrificed",
                &spell_stack(json!([])),
                Some(&mut chooser),
            )
            .expect("an effect's sacrifice");
        let position = engine
            .permanent_position("lethal")
            .expect("the damaged creature");
        engine.state.players[position.0].battlefield[position.1].damage_marked = 99;
        engine
            .check_state_based_actions_with_provider(Some(&mut chooser))
            .expect("a lethal damage state-based action");
        engine.state.stack.push(StackObject {
            id: "stack:countered".to_string(),
            controller: "player-1".to_string(),
            card: test_instance(
                "countered",
                test_definition("countered", "Instant"),
                "player-1",
            ),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        });
        admit(&mut engine);
        engine
            .counter_stack_object_with(
                "stack:countered",
                "counter",
                "player-0",
                false,
                Some(&mut chooser),
            )
            .expect("a countered spell");
        assert_eq!(
            chooser.asked,
            vec![("player-1".to_string(), 2); 3],
            "two outcomes, each time asked to the affected player"
        );
        for id in ["sacrificed", "lethal", "countered"] {
            assert_eq!(void_counters(&engine, 1, id), expected, "{id}");
        }
    }
}

/// `If that creature would die this turn, exile it instead` and `if it would
/// leave the battlefield, exile it instead`, installed on one creature.
fn install_own_exiles(engine: &mut GameEngine, id: &str, dying: usize, leaving: bool) {
    let turn = engine.state.turn_number;
    for _ in 0..dying {
        engine.state.rule_modifiers.push(json!({
            "kind": "exileIfDiesThisTurn", "instanceId": id, "expiresAfterTurn": turn,
        }));
    }
    if leaving {
        engine
            .state
            .rule_modifiers
            .push(json!({ "kind": "exileIfLeavesBattlefield", "cardInstanceId": id }));
    }
}

fn die(
    engine: &mut GameEngine,
    id: &str,
    together: bool,
    chooser: Option<&mut dyn DecisionProvider>,
) {
    if together {
        engine
            .destroy_permanent_collection_from_stack_with(
                vec![id.to_string()],
                false,
                &spell_stack(json!([])),
                chooser,
            )
            .expect("a destruction by a spell");
    } else {
        engine
            .move_permanent_to_graveyard_with(id, "destroyed", chooser)
            .expect("a single destruction");
    }
}

/// `If a creature an opponent controls would die, exile it instead`, as the
/// engine's own rule on the permanent's controller, twice on the table.
fn opponents_dying_creatures_exiled() -> Value {
    json!({ "kind": "exileOpponentCreatureInsteadOfDying", "player": controller() })
}

/// Several effects that each only exile a dying creature lead to the same
/// event: nothing is asked and no path refuses the move (CR 616.1).
#[test]
fn several_plain_exiles_of_a_dying_creature_need_no_choice() {
    for together in [false, true] {
        let mut engine = test_engine(2);
        install_source(&mut engine, "leyline", every_graveyard_exiled());
        install_source(
            &mut engine,
            "first-judge",
            opponents_dying_creatures_exiled(),
        );
        install_source(
            &mut engine,
            "second-judge",
            opponents_dying_creatures_exiled(),
        );
        creature(&mut engine, 1, "victim");
        install_own_exiles(&mut engine, "victim", 2, true);
        die(&mut engine, "victim", together, None);
        assert_eq!(void_counters(&engine, 1, "victim"), Some(0), "{together}");
        assert!(!died(&engine, "victim"));
    }
}

/// An unearthed creature also under a replacement that adds a counter: its
/// controller chooses, whichever way it is destroyed.
#[test]
fn an_exile_of_the_creature_itself_competes_with_a_void_exile() {
    for together in [false, true] {
        for (preferred, expected) in [("walker", 1), ("victim", 0)] {
            let mut engine = test_engine(2);
            install_source(&mut engine, "walker", void_exile());
            creature(&mut engine, 1, "victim");
            install_own_exiles(&mut engine, "victim", 1, true);
            let mut chooser = OrderedOutcomes {
                preferred,
                asked: Vec::new(),
            };
            die(&mut engine, "victim", together, Some(&mut chooser));
            assert_eq!(chooser.asked, vec![("player-1".to_string(), 2)]);
            assert_eq!(void_counters(&engine, 1, "victim"), Some(expected));
        }
    }
}

/// An exile with a void counter and a plain one, both of player-0, on every
/// card going to an opponent's graveyard.
fn void_and_plain_exiles() -> GameEngine {
    let mut engine = test_engine(2);
    install_source(&mut engine, "walker", void_exile());
    install_source(
        &mut engine,
        "leyline",
        json!({
            "kind": "replaceGraveyardDestination",
            "graveyardOwners": { "kind": "opponentsOf", "player": controller() },
            "to": { "kind": "exile" },
            "from": { "kind": "anyZone" },
        }),
    );
    engine
}

/// Player-1 plays `land` from hand in their main phase.
fn play_land(engine: &mut GameEngine, land: CardDefinition, provider: &mut dyn DecisionProvider) {
    engine.state.players[1].hand = vec![test_instance("land", land, "player-1")];
    engine.state.players[1].land_plays_remaining = 1;
    engine.state.active_player = 1;
    engine.state.priority_player = Some(1);
    engine.state.step = GameStep::PrecombatMain;
    admit(engine);
    let action = engine
        .legal_priority_actions(1)
        .into_iter()
        .find(|action| action.kind == ActionKind::PlayLand)
        .expect("the land can be played");
    engine
        .apply_checked_priority_action(&action, provider)
        .expect("the land is played");
}

/// A land that enters goes to no graveyard: an opponent's two different
/// graveyard replacements neither stop the land play nor ask about it.
#[test]
fn a_land_enters_under_two_different_graveyard_replacements() {
    let mut engine = void_and_plain_exiles();
    let mut chooser = OrderedOutcomes {
        preferred: "walker",
        asked: Vec::new(),
    };
    play_land(
        &mut engine,
        test_definition("land", "Basic Land - Forest"),
        &mut chooser,
    );
    assert!(in_zone(&engine, 1, "battlefield", "land"));
    assert!(chooser.asked.is_empty(), "nothing goes to a graveyard");
}

/// A land put into its owner's graveyard instead of entering does go there:
/// its owner chooses between the two exiles.
#[test]
fn a_land_that_does_not_enter_is_moved_as_its_owner_chooses() {
    for (preferred, expected) in [("walker", 1), ("leyline", 0)] {
        let mut engine = void_and_plain_exiles();
        let mut land = test_definition("land", "Land");
        land.rules = vec![json!({
            "kind": "replacementEffect",
            "source": { "kind": "self" },
            "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
            "decisions": [{
                "id": "entryCost",
                "kind": "payEntryCost",
                "cost": {
                    "kind": "sacrificePermanent",
                    "where": { "kind": "subtypeContains", "value": "Swamp" },
                },
                "optional": false,
            }],
            "replacement": [{
                "kind": "conditional",
                "condition": { "kind": "costWasPaid", "decisionId": "entryCost", "value": false },
                "then": [{ "kind": "replaceEntryDestination", "destination": "graveyard" }],
                "else": [],
            }],
        })];
        let mut chooser = OrderedOutcomes {
            preferred,
            asked: Vec::new(),
        };
        play_land(&mut engine, land, &mut chooser);
        assert_eq!(chooser.asked, vec![("player-1".to_string(), 2)]);
        assert_eq!(void_counters(&engine, 1, "land"), Some(expected));
    }
}

/// An effect that puts cards into their owners' graveyards asks for each
/// card under two different replacements, and for no other.
#[test]
fn an_effect_moving_cards_to_graveyards_asks_the_owner_of_each() {
    let mut engine = void_and_plain_exiles();
    engine.state.players[1].hand = vec![test_instance(
        "theirs",
        test_definition("theirs", "Instant"),
        "player-1",
    )];
    engine.state.players[0].hand = vec![test_instance(
        "mine",
        test_definition("mine", "Instant"),
        "player-0",
    )];
    admit(&mut engine);
    let effects = json!([{
        "kind": "moveCards",
        "cards": { "kind": "boundObjects", "binding": "picked" },
        "to": {
            "kind": "graveyard",
            "player": { "kind": "ownerOf", "object": { "kind": "candidate" } },
        },
    }]);
    let mut chooser = OrderedOutcomes {
        preferred: "walker",
        asked: Vec::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &effects,
        &spell_stack(effects.clone()),
        &mut BTreeMap::from([(
            "picked".to_string(),
            RuntimeBinding::Objects(vec!["theirs".to_string(), "mine".to_string()]),
        )]),
        &mut BTreeMap::new(),
        &mut chooser,
    )
    .expect("both cards move");
    assert_eq!(chooser.asked, vec![("player-1".to_string(), 2)]);
    assert_eq!(void_counters(&engine, 1, "theirs"), Some(1));
    assert!(in_zone(&engine, 0, "graveyard", "mine"));
}

/// Permanents destroyed together: each one's controller chooses for it, and
/// a permanent of the replacements' controller simply dies.
#[test]
fn simultaneous_deaths_are_each_ordered_by_their_controller() {
    let mut engine = void_and_plain_exiles();
    for id in ["first", "second"] {
        creature(&mut engine, 1, id);
    }
    creature(&mut engine, 0, "mine");
    let mut chooser = OrderedOutcomes {
        preferred: "walker",
        asked: Vec::new(),
    };
    engine
        .destroy_permanent_collection_from_stack_with(
            vec!["first".into(), "second".into(), "mine".into()],
            false,
            &spell_stack(json!([])),
            Some(&mut chooser),
        )
        .expect("all three are destroyed");
    assert_eq!(chooser.asked, vec![("player-1".to_string(), 2); 2]);
    assert_eq!(void_counters(&engine, 1, "first"), Some(1));
    assert_eq!(void_counters(&engine, 1, "second"), Some(1));
    assert!(died(&engine, "mine"));
}

/// Discards the card `discarded`, then orders the replacements.
struct CleanupDiscard(OrderedOutcomes);
impl DecisionProvider for CleanupDiscard {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind != DecisionKind::Discard {
            return self.0.choose(state, request);
        }
        request
            .options
            .iter()
            .position(|option| option.card_instance_id.as_deref() == Some("discarded"))
            .ok_or_else(|| EngineError::new("the card is not offered"))
    }
}

/// The discard down to the maximum hand size asks like any other discard.
#[test]
fn a_cleanup_discard_is_moved_as_its_owner_chooses() {
    let mut engine = void_and_plain_exiles();
    engine.state.active_player = 1;
    engine.state.players[1].hand = (0..7)
        .map(|index| format!("kept-{index}"))
        .chain(["discarded".to_string()])
        .map(|id| test_instance(&id, test_definition(&id, "Instant"), "player-1"))
        .collect();
    admit(&mut engine);
    let mut chooser = CleanupDiscard(OrderedOutcomes {
        preferred: "walker",
        asked: Vec::new(),
    });
    engine.cleanup(&mut chooser).expect("one card is discarded");
    assert_eq!(chooser.0.asked, vec![("player-1".to_string(), 2)]);
    assert_eq!(void_counters(&engine, 1, "discarded"), Some(1));
    assert_eq!(engine.state.players[1].hand.len(), 7);
}
