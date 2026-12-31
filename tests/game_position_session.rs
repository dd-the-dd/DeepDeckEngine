//! Sessions that start from an explicit game position (synthetic cards only).

use mtg_engine::engine::{
    ActionKind, CardDefinition, DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError,
    GameEngine, GamePosition, GameSetup, GameState, GameStep, PlayerDeck, TargetRef,
};
use mtg_engine::session::{
    CreateGameSessionRequest, GameSessionManager, GameSessionView, SubmitGameSessionAction,
};
use serde_json::{Value, json};

fn card(id: &str, name: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: String::new(),
        power: None,
        toughness: None,
        rules: Vec::new(),
    }
}

fn creature(id: &str, name: &str, power: &str, toughness: &str) -> CardDefinition {
    let mut definition = card(id, name, "Creature - Beast");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    definition
}

/// "When this creature enters, you gain 3 life."
fn life_gainer(id: &str) -> CardDefinition {
    let mut definition = creature(id, "Life Gainer", "1", "1");
    definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 3 },
        }],
    })];
    definition
}

fn double_faced(id: &str) -> CardDefinition {
    let mut definition = creature(id, "Day Face", "1", "1");
    definition.rules = vec![json!({
        "kind": "rulesMarker",
        "text": "Transformable card faces.",
        "transformFaces": [
            { "name": "Day Face", "typeLine": "Creature - Human", "manaCost": "{1}",
              "power": "1", "toughness": "1" },
            { "name": "Night Face", "typeLine": "Creature - Werewolf", "manaCost": "",
              "power": "4", "toughness": "4" },
        ],
    })];
    definition
}

fn setup() -> GameSetup {
    GameSetup {
        players: vec![
            PlayerDeck {
                id: "p1".to_string(),
                name: "One".to_string(),
                starting_life: 20,
                cards: vec![
                    creature("bear", "Bear", "2", "2"),
                    creature("giant", "Giant", "3", "3"),
                    card("aura", "Strength Aura", "Enchantment - Aura"),
                    card("bolt", "Bolt", "Instant"),
                    card("forest", "Forest", "Basic Land - Forest"),
                    card("island", "Island", "Basic Land - Island"),
                    card("swamp", "Swamp", "Basic Land - Swamp"),
                    double_faced("dfc"),
                    life_gainer("gainer"),
                    life_gainer("gainer"),
                    card("unlisted", "Unlisted", "Sorcery"),
                ],
            },
            PlayerDeck {
                id: "p2".to_string(),
                name: "Two".to_string(),
                starting_life: 20,
                cards: vec![
                    creature("wall", "Wall", "0", "4"),
                    creature("stolen", "Stolen Beast", "2", "3"),
                    card("plains", "Plains", "Basic Land - Plains"),
                ],
            },
        ],
        opening_hand_size: 0,
        starting_player: 0,
    }
}

/// Every supported card modifier in one position.
fn full_position() -> Value {
    json!({
        "turnNumber": 3,
        "activePlayerId": "p1",
        "step": "declareBlockers",
        "players": [
            {
                "playerId": "p1",
                "life": 7,
                "counters": { "poison": 2 },
                "landsPlayedThisTurn": 1,
                "manaPool": ["G"],
                "hand": [{ "definitionId": "bolt" }],
                "library": [{ "definitionId": "island" }, { "definitionId": "swamp" }],
                "graveyard": [{ "definitionId": "forest" }],
                "exile": [{ "definition": card("outsider", "Outsider", "Sorcery") }],
                "battlefield": [
                    { "definitionId": "bear", "localId": "bear", "tapped": true,
                      "counters": { "+1/+1": 2 }, "damage": 1, "attacking": "p2",
                      "noEnterTriggers": true },
                    { "definitionId": "aura", "attachedTo": "bear", "noEnterTriggers": true },
                    { "definition": creature("soldier", "Soldier", "1", "1"), "isToken": true,
                      "enteredThisTurn": true, "noEnterTriggers": true },
                    { "definitionId": "dfc", "transformed": true, "noEnterTriggers": true },
                    { "definitionId": "gainer", "localId": "fires" },
                    { "definitionId": "gainer", "localId": "silent", "noEnterTriggers": true },
                    { "definitionId": "stolen", "ownerId": "p2", "noEnterTriggers": true }
                ]
            },
            {
                "playerId": "p2",
                "life": 20,
                "battlefield": [
                    { "definitionId": "wall", "localId": "wall", "blocking": "bear" }
                ]
            }
        ]
    })
}

fn permanent<'a>(
    engine: &'a GameEngine,
    controller: &str,
    name: &str,
) -> &'a mtg_engine::engine::CardInstance {
    engine
        .state()
        .players
        .iter()
        .find(|player| player.id == controller)
        .and_then(|player| {
            player
                .battlefield
                .iter()
                .find(|card| card.definition.name == name)
        })
        .unwrap_or_else(|| panic!("{controller} controls no {name}"))
}

#[test]
fn position_places_every_supported_card_modifier() {
    let position: GamePosition = serde_json::from_value(full_position()).unwrap();
    let mut engine = GameEngine::new(setup(), 11).unwrap();
    engine.configure_game_position(&position).unwrap();
    let state = engine.state();

    assert_eq!(state.turn_number, 3);
    assert_eq!(state.step, GameStep::DeclareBlockers);
    assert_eq!(state.players[state.active_player].id, "p1");
    let one = &state.players[0];
    assert_eq!(one.life, 7);
    assert_eq!(one.counters.get("poison"), Some(&2));
    assert_eq!(one.land_plays_remaining, 0, "one land was already played");
    assert_eq!(one.mana_pool.len(), 1);
    assert_eq!(one.hand.len(), 1);
    // The engine draws from the end: the first listed card is the top card.
    let library = one
        .library
        .iter()
        .map(|card| card.definition.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(library, ["swamp", "island"]);
    assert_eq!(one.graveyard[0].definition.id, "forest");
    assert_eq!(one.exile[0].definition.id, "outsider");
    assert!(
        !one.hand
            .iter()
            .chain(&one.library)
            .chain(&one.battlefield)
            .any(|card| card.definition.id == "unlisted"),
        "deck cards outside the position leave the game"
    );

    let bear = permanent(&engine, "p1", "Bear");
    assert!(bear.tapped);
    assert_eq!(bear.counters.get("+1/+1"), Some(&2));
    assert_eq!(bear.damage_marked, 1);
    assert_eq!(bear.flags.get("attacking"), Some(&true));
    let aura = permanent(&engine, "p1", "Strength Aura");
    assert_eq!(aura.attached_to.as_deref(), Some(bear.instance_id.as_str()));
    let soldier = permanent(&engine, "p1", "Soldier");
    assert!(soldier.definition.is_token);
    assert!(soldier.summoning_sick);
    assert_eq!(soldier.flags.get("enteredThisTurn"), Some(&true));
    assert!(!bear.summoning_sick);
    assert!(!bear.flags.contains_key("enteredThisTurn"));
    let night = permanent(&engine, "p1", "Night Face");
    assert_eq!(night.flags.get("transformed"), Some(&true));
    assert_eq!(night.definition.power.as_deref(), Some("4"));
    let stolen = permanent(&engine, "p1", "Stolen Beast");
    assert_eq!(
        (stolen.owner.as_str(), stolen.controller.as_str()),
        ("p2", "p1")
    );
    let wall = permanent(&engine, "p2", "Wall");
    assert_eq!(wall.flags.get("blocking"), Some(&true));

    assert_eq!(state.combat.attackers.len(), 1);
    assert_eq!(state.combat.attackers[0].attacker_id, bear.instance_id);
    assert_eq!(
        state.combat.attackers[0].defender,
        TargetRef::Player {
            player_id: "p2".to_string()
        }
    );
    assert_eq!(state.combat.blockers.len(), 1);
    assert_eq!(state.combat.blockers[0].blocker_id, wall.instance_id);

    // Only the permanent without noEnterTriggers fired its enters trigger.
    assert_eq!(state.stack.len(), 1);
    assert_eq!(one.battlefield[4].definition.id, "gainer");
    assert_eq!(
        state.stack[0].card.instance_id,
        one.battlefield[4].instance_id
    );
    assert!(
        state
            .events
            .iter()
            .any(|event| event.kind == "gamePositionConfigured")
    );
}

/// Passes priority and declares nothing; records the decisions it saw.
#[derive(Default)]
struct Passer {
    seen: Vec<(DecisionKind, GameStep)>,
}

impl DecisionProvider for Passer {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.seen.push((request.kind.clone(), state.step.clone()));
        Ok(request
            .options
            .iter()
            .position(|option| {
                matches!(
                    option.kind,
                    ActionKind::PassPriority
                        | ActionKind::FinishAttackers
                        | ActionKind::FinishBlockers
                )
            })
            .unwrap_or(0))
    }
}

#[test]
fn turn_resumes_inside_combat_with_declared_attackers_and_blockers() {
    let position: GamePosition = serde_json::from_value(full_position()).unwrap();
    let mut engine = GameEngine::new(setup(), 11).unwrap();
    engine.configure_game_position(&position).unwrap();
    let mut passer = Passer::default();
    engine.run_next_turn(&mut passer, 10).unwrap();
    let state = engine.state();

    assert!(
        !passer
            .seen
            .iter()
            .any(|(kind, _)| matches!(kind, DecisionKind::Attackers | DecisionKind::Blockers)),
        "attackers and blockers come from the position: {:?}",
        passer.seen
    );
    // The enters trigger resolved in the declare blockers step: 7 + 3 life.
    assert_eq!(state.players[0].life, 10);
    // The 4/4 Bear (two +1/+1 counters) destroyed its 0/4 blocker.
    assert!(state.players[1].battlefield.is_empty());
    assert_eq!(state.players[1].graveyard[0].definition.id, "wall");
    assert_eq!(state.players[1].life, 20);
    // The resumed turn ended; the next one belongs to the other player.
    assert_eq!(state.turn_number, 4);
    assert_eq!(state.players[state.active_player].id, "p2");
}

/// A one-turn puzzle: attack with the Giant for exactly lethal.
fn lethal_request() -> CreateGameSessionRequest {
    serde_json::from_value(json!({
        "setup": setup(),
        "seed": 5,
        "maxTurns": 4,
        "recordAnalytics": false,
        "humanPlayerIds": ["p1", "p2"],
        "position": {
            "turnNumber": 4,
            "activePlayerId": "p1",
            "step": "precombatMain",
            "players": [
                {
                    "playerId": "p1",
                    "life": 1,
                    "hand": [{ "definitionId": "forest" }],
                    "library": [{ "definitionId": "island" }],
                    "battlefield": [
                        { "definitionId": "giant", "noEnterTriggers": true },
                        { "definitionId": "bear", "enteredThisTurn": true,
                          "noEnterTriggers": true }
                    ]
                },
                { "playerId": "p2", "life": 3, "library": [{ "definitionId": "plains" }] }
            ]
        }
    }))
    .expect("the documented request schema deserializes")
}

fn submit(
    manager: &GameSessionManager,
    view: &GameSessionView,
    kind: ActionKind,
) -> GameSessionView {
    let decision = view
        .decision
        .as_ref()
        .expect("the session awaits a decision");
    let action = decision
        .options
        .iter()
        .find(|action| action.kind == kind)
        .unwrap_or_else(|| panic!("no {kind:?} in {:?}", decision.options));
    manager
        .submit(
            &view.session_id,
            SubmitGameSessionAction {
                revision: view.revision,
                decision_id: decision.id.clone(),
                action_id: action.id.clone(),
                open: None,
                close: false,
                pay: None,
                number_value: None,
                card_instance_ids: None,
                card_name: None,
            },
        )
        .expect("an offered action resumes the session")
}

#[test]
fn session_starts_at_the_position_and_plays_a_decision_from_it() {
    let manager = GameSessionManager::new();
    let mut view = manager
        .create(lethal_request())
        .expect("position session starts");

    // The game opens inside the position: no mulligan, draw or upkeep.
    let decision = view.decision.as_ref().expect("first decision");
    assert_eq!(decision.kind, DecisionKind::Priority);
    assert_eq!(decision.player_id, "p1");
    assert_eq!(view.state.turn_number, 4);
    assert_eq!(view.state.step, GameStep::PrecombatMain);
    assert_eq!(view.state.players[0].hand.len(), 1);
    assert_eq!(view.state.players[0].library.len(), 1);
    assert!(
        decision
            .options
            .iter()
            .any(|action| action.kind == ActionKind::PlayLand),
        "no land was played yet this turn, so the Forest can be played"
    );

    let mut declared = false;
    for _ in 0..20 {
        let Some(decision) = view.decision.as_ref() else {
            break;
        };
        view = match decision.kind {
            DecisionKind::Attackers if !declared => {
                let attackers = decision
                    .options
                    .iter()
                    .filter(|action| action.kind == ActionKind::DeclareAttacker)
                    .filter_map(|action| action.attacker_id.clone())
                    .collect::<Vec<_>>();
                let giant = &view.state.players[0].battlefield[0].instance_id;
                assert_eq!(
                    &attackers,
                    &[giant.clone()],
                    "the summoning-sick Bear cannot attack"
                );
                declared = true;
                submit(&manager, &view, ActionKind::DeclareAttacker)
            }
            DecisionKind::Attackers => submit(&manager, &view, ActionKind::FinishAttackers),
            DecisionKind::Blockers => submit(&manager, &view, ActionKind::FinishBlockers),
            _ => submit(&manager, &view, ActionKind::PassPriority),
        };
    }

    assert!(declared);
    let outcome = view
        .state
        .outcome
        .as_ref()
        .expect("the attack ends the game");
    assert_eq!(outcome.winner.as_deref(), Some("p1"));
    assert_eq!(
        view.state.turn_number, 4,
        "the game ends in the position's turn"
    );
    manager.remove(&view.session_id).ok();
}

/// The `knownLibraryCards` records of a configured position: (library owner,
/// viewer, card names top first). The HTTP projection shows exactly those
/// cards to their viewer.
fn known_libraries(engine: &GameEngine) -> Vec<(String, String, Vec<String>)> {
    let state = engine.state();
    let name = |instance_id: &str| {
        state
            .players
            .iter()
            .flat_map(|player| &player.library)
            .find(|card| card.instance_id == instance_id)
            .map(|card| card.definition.name.clone())
            .expect("a known card is in a library")
    };
    state
        .rule_modifiers
        .iter()
        .filter(|modifier| modifier["kind"] == "knownLibraryCards")
        .map(|modifier| {
            (
                modifier["playerId"].as_str().unwrap().to_string(),
                modifier["viewerId"].as_str().unwrap().to_string(),
                modifier["cardInstanceIds"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| name(id.as_str().unwrap()))
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn a_position_library_known_to_its_owner_is_known_in_order() {
    let mut position = full_position();
    position["step"] = json!("precombatMain");
    for card in position["players"][0]["battlefield"]
        .as_array_mut()
        .unwrap()
    {
        card.as_object_mut().unwrap().remove("attacking");
    }
    position["players"][1]["battlefield"][0]
        .as_object_mut()
        .unwrap()
        .remove("blocking");
    let configure = |position: &Value| {
        let position: GamePosition = serde_json::from_value(position.clone()).unwrap();
        let mut engine = GameEngine::new(setup(), 11).unwrap();
        engine.configure_game_position(&position).unwrap();
        engine
    };
    // A library's order is hidden by default (CR 401.2).
    assert!(known_libraries(&configure(&position)).is_empty());

    position["players"][0]["libraryKnownTo"] = json!(["p1"]);
    assert_eq!(
        known_libraries(&configure(&position)),
        [(
            "p1".to_string(),
            "p1".to_string(),
            vec!["Island".to_string(), "Swamp".to_string()]
        )],
        "the owner knows its whole library, top card first; the opponent learns nothing"
    );
}

#[test]
fn invalid_positions_are_rejected() {
    let cases: [(&str, fn(&mut Value)); 7] = [
        (
            "a library known to someone who is not a player",
            |request| {
                request["position"]["players"][0]["libraryKnownTo"] = json!(["p3"]);
            },
        ),
        ("unknown deck card", |request| {
            request["position"]["players"][0]["hand"] = json!([{ "definitionId": "missing" }]);
        }),
        ("one copy used twice", |request| {
            request["position"]["players"][0]["hand"] =
                json!([{ "definitionId": "bolt" }, { "definitionId": "bolt" }]);
        }),
        ("permanent state outside the battlefield", |request| {
            request["position"]["players"][0]["hand"] =
                json!([{ "definitionId": "bolt", "tapped": true }]);
        }),
        ("attacking outside combat", |request| {
            request["position"]["players"][0]["battlefield"][0]["attacking"] = json!("p2");
        }),
        ("a player is missing", |request| {
            request["position"]["players"].as_array_mut().unwrap().pop();
        }),
        ("training mode", |request| {
            request["gameMode"] = json!("training");
        }),
    ];
    for (label, mutate) in cases {
        let mut request = serde_json::to_value(lethal_request()).unwrap();
        mutate(&mut request);
        let request: CreateGameSessionRequest = serde_json::from_value(request).unwrap();
        assert!(
            GameSessionManager::new().create(request).is_err(),
            "{label} must be rejected"
        );
    }
}

/// A {W} 1/1 adventurer whose {1}{W} sorcery Adventure gains 2 life.
fn adventurer(id: &str) -> CardDefinition {
    let mut definition = creature(id, "Adventurer", "1", "1");
    definition.mana_cost = "{W}".to_string();
    definition.rules = vec![json!({
        "kind": "adventureSpell",
        "spell": {
            "id": format!("{id}:adventure"),
            "name": "Little Quest",
            "typeLine": "Sorcery - Adventure",
            "manaCost": "{1}{W}",
            "rules": [{
                "kind": "spellAbility",
                "source": { "kind": "self" },
                "effects": [{
                    "kind": "gainLife",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "amount": { "kind": "integer", "value": 2 },
                }],
            }],
        },
    })];
    definition
}

/// p1 in its main phase with {W} floating, a land to play (so the session
/// stops for a decision) and two adventurer cards in exile: the first on an
/// adventure, the second exiled some other way.
fn adventure_position_request(first: Value) -> CreateGameSessionRequest {
    let mut setup = setup();
    setup.players[0].cards.push(adventurer("adventurer"));
    setup.players[0].cards.push(adventurer("adventurer"));
    serde_json::from_value(json!({
        "setup": setup,
        "seed": 5,
        "maxTurns": 4,
        "recordAnalytics": false,
        "humanPlayerIds": ["p1", "p2"],
        "position": {
            "turnNumber": 4,
            "activePlayerId": "p1",
            "step": "precombatMain",
            "players": [
                {
                    "playerId": "p1",
                    "life": 20,
                    "manaPool": ["W"],
                    "hand": [{ "definitionId": "forest" }],
                    "library": [{ "definitionId": "island" }],
                    "exile": [first, { "definitionId": "adventurer" }]
                },
                { "playerId": "p2", "life": 20, "library": [{ "definitionId": "plains" }] }
            ]
        }
    }))
    .expect("the documented request schema deserializes")
}

fn exile_casts(view: &GameSessionView) -> Vec<String> {
    let exiled = view.state.players[0]
        .exile
        .iter()
        .map(|card| card.instance_id.clone())
        .collect::<Vec<_>>();
    view.decision
        .as_ref()
        .expect("the session awaits a decision")
        .options
        .iter()
        .filter(|action| action.kind == ActionKind::CastSpell)
        .filter_map(|action| action.card_instance_id.clone())
        .filter(|id| exiled.contains(id))
        .collect()
}

/// CR 715.3d: a position can put an adventurer card in exile on an
/// adventure. Its owner may cast it as its creature from there, with normal
/// costs; a copy exiled some other way cannot be cast. Casting it ends the
/// permission, so the card is no longer on an adventure.
#[test]
fn a_position_card_on_an_adventure_is_cast_as_its_creature_from_exile() {
    let manager = GameSessionManager::new();
    let view = manager
        .create(adventure_position_request(
            json!({ "definitionId": "adventurer", "onAdventure": true }),
        ))
        .expect("position session starts");
    let on_adventure = view.state.players[0].exile[0].instance_id.clone();
    assert_eq!(
        exile_casts(&view),
        [on_adventure.clone()],
        "only the card on an adventure is castable from exile"
    );
    let decision = view.decision.as_ref().unwrap();
    let cast = decision
        .options
        .iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(on_adventure.as_str())
        })
        .unwrap();
    assert_eq!(cast.label, "Cast Adventurer from exile");
    let view = manager
        .submit(
            &view.session_id,
            SubmitGameSessionAction {
                revision: view.revision,
                decision_id: decision.id.clone(),
                action_id: cast.id.clone(),
                number_value: None,
                card_instance_ids: None,
                card_name: None,
            },
        )
        .expect("the creature is cast from exile");
    assert!(
        view.state.players[0]
            .exile
            .iter()
            .all(|card| card.instance_id != on_adventure),
        "the creature left exile"
    );
    assert!(
        view.state
            .permissions
            .iter()
            .all(|permission| permission["kind"] != "adventureCastPermission"),
        "casting it ended the adventure"
    );
    manager.remove(&view.session_id).ok();

    // The same position without the marker offers no cast from exile.
    let view = manager
        .create(adventure_position_request(
            json!({ "definitionId": "adventurer" }),
        ))
        .expect("position session starts");
    assert!(exile_casts(&view).is_empty());
    manager.remove(&view.session_id).ok();
}

#[test]
fn only_an_exiled_adventurer_card_can_be_on_an_adventure() {
    let cases: [(&str, fn(&mut Value)); 3] = [
        ("on an adventure in hand", |request| {
            let player = &mut request["position"]["players"][0];
            player["exile"].as_array_mut().unwrap().remove(0);
            player["hand"] = json!([{ "definitionId": "adventurer", "onAdventure": true }]);
        }),
        ("on an adventure on the battlefield", |request| {
            let player = &mut request["position"]["players"][0];
            player["exile"].as_array_mut().unwrap().remove(0);
            player["battlefield"] = json!([
                { "definitionId": "adventurer", "onAdventure": true, "noEnterTriggers": true }
            ]);
        }),
        ("a card without an Adventure", |request| {
            request["position"]["players"][0]["exile"][0] =
                json!({ "definitionId": "bear", "onAdventure": true });
        }),
    ];
    for (label, mutate) in cases {
        let mut request = serde_json::to_value(adventure_position_request(
            json!({ "definitionId": "adventurer" }),
        ))
        .unwrap();
        mutate(&mut request);
        let request: CreateGameSessionRequest = serde_json::from_value(request).unwrap();
        assert!(
            GameSessionManager::new().create(request).is_err(),
            "{label} must be rejected"
        );
    }
}
