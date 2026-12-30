//! Runtime proofs of the batch 24 engine-gap primitives:
//!
//! - keyword-action and zone-card resolution costs (CR 118.12, 701.57
//!   collect evidence, 701.61 forage, mill, a graveyard card exiled or put
//!   on the bottom of its owner's library) are offered to their payer,
//!   revalidated when paid, and count as unpaid when they cannot be paid;
//! - an `unless` payment followed by `If they do` runs its outcome only
//!   when the payment was made (CR 608.2c);
//! - a static alternative cost for spells cast from exile (CR 118.9) is an
//!   optional declaration of a cast some other permission allows, usable
//!   once each turn; it never permits the cast by itself.
//!
//! The parser side is pinned by the parser fixture
//! `engine-gaps-lane-batch24.json`. Helpers are local so the module also
//! runs on its own.
use super::*;

fn definition(id: &str, type_line: &str) -> CardDefinition {
    let creature = type_line.contains("Creature");
    CardDefinition {
        id: id.to_string(),
        is_commander: false,
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        mana_cost: "{0}".to_string(),
        name: id.to_string(),
        power: creature.then(|| "2".to_string()),
        rules: Vec::new(),
        toughness: creature.then(|| "2".to_string()),
        type_line: type_line.to_string(),
    }
}

fn instance(id: &str, player: usize, definition: CardDefinition) -> CardInstance {
    let mut card = card_instance(&format!("player-{player}"), &definition, 0);
    card.instance_id = id.to_string();
    card.summoning_sick = false;
    card
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Basic Land - Plains");
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 7,
            players: (0..2)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 12],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        31,
    )
    .expect("test setup is valid");
    engine.state.step = GameStep::Upkeep;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    for player in &mut engine.state.players {
        player.battlefield.clear();
        player.graveyard.clear();
    }
    engine
}

/// The canonical rules of one real card; each must be executable.
fn parsed_rules(name: &str, type_line: &str, oracle_text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{name}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        .collect()
}

fn executable_rule(name: &str, type_line: &str, oracle_text: &str, ability: usize) -> Value {
    let rule = parsed_rules(name, type_line, oracle_text)[ability].clone();
    assert!(rule_is_executable(&rule), "{name}: {rule:#}");
    rule
}

fn admit(engine: &mut GameEngine) {
    for index in 0..engine.state.players.len() {
        for zone in [false, true] {
            let mut cards = if zone {
                std::mem::take(&mut engine.state.players[index].graveyard)
            } else {
                std::mem::take(&mut engine.state.players[index].battlefield)
            };
            for card in &mut cards {
                if GameEngine::tracked_zone_identity(card).is_none() {
                    engine
                        .assign_new_object_incarnation(card)
                        .expect("admit test object");
                }
            }
            if zone {
                engine.state.players[index].graveyard = cards;
            } else {
                engine.state.players[index].battlefield = cards;
            }
        }
    }
}

/// Pays (or declines) every offered resolution cost with its first option.
struct Payer {
    pay: bool,
}

impl DecisionProvider for Payer {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let wanted = if self.pay {
            ActionKind::ChooseResolution
        } else {
            ActionKind::DeclinePayment
        };
        Ok(request
            .options
            .iter()
            .position(|option| option.kind == wanted)
            .unwrap_or(0))
    }
}

/// Resolves `rule` for the permanent `source` controlled by player 0.
fn resolve(engine: &mut GameEngine, rule: &Value, source: &str, pay: bool) {
    admit(engine);
    let card = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == source)
        .cloned()
        .expect("the source is on the battlefield");
    let stack_object = StackObject {
        id: "stack:b24".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(rule["kind"].as_str().unwrap_or_default().to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut Payer { pay },
        )
        .expect("the resolution cost frame resolves");
}

fn on_battlefield(engine: &GameEngine, id: &str) -> bool {
    engine.state.players[0]
        .battlefield
        .iter()
        .any(|card| card.instance_id == id)
}

fn in_zone(cards: &[CardInstance], id: &str) -> bool {
    cards.iter().any(|card| card.instance_id == id)
}

/// A creature source on player 0's battlefield plus graveyard cards, the
/// last one on top (CR 404.1 keeps graveyard order).
fn setup(graveyard: &[(&str, &str)]) -> GameEngine {
    let mut engine = engine();
    engine.state.players[0].battlefield = vec![instance(
        "source",
        0,
        definition("source", "Creature - Beast"),
    )];
    engine.state.players[0].graveyard = graveyard
        .iter()
        .map(|(id, type_line)| instance(id, 0, definition(id, type_line)))
        .collect();
    engine
}

/// Every real card of the lane compiles to rules the runtime executes.
#[test]
fn the_engine_gap_cards_compile_to_executable_rules() {
    let cards = [
        (
            "Deep Spawn",
            "Creature \u{2014} Homarid",
            "Trample\nAt the beginning of your upkeep, sacrifice this creature unless you mill two cards.\n{U}: This creature gains shroud until end of turn and doesn't untap during your next untap step. Tap this creature. (A creature with shroud can't be the target of spells or abilities.)",
        ),
        (
            "Barrow Ghoul",
            "Creature \u{2014} Zombie",
            "At the beginning of your upkeep, sacrifice this creature unless you exile the top creature card of your graveyard.",
        ),
        (
            "Gurzigost",
            "Creature \u{2014} Beast",
            "At the beginning of your upkeep, sacrifice this creature unless you put two cards from your graveyard on the bottom of your library.\n{G}{G}, Discard a card: You may have this creature assign its combat damage this turn as though it weren't blocked.",
        ),
        (
            "Bushy Bodyguard",
            "Creature \u{2014} Squirrel Warrior",
            "Offspring {2} (You may pay an additional {2} as you cast this spell. If you do, when this creature enters, create a 1/1 token copy of it.)\nWhen this creature enters, you may forage. If you do, put two +1/+1 counters on it. (To forage, exile three cards from your graveyard or sacrifice a Food.)",
        ),
        (
            "Treetop Sentries",
            "Creature \u{2014} Squirrel Archer",
            "Reach\nWhen this creature enters, you may forage. If you do, draw a card. (To forage, exile three cards from your graveyard or sacrifice a Food.)",
        ),
        (
            "Curious Forager",
            "Creature \u{2014} Squirrel Druid",
            "When this creature enters, you may forage. When you do, return target permanent card from your graveyard to your hand. (To forage, exile three cards from your graveyard or sacrifice a Food.)",
        ),
        (
            "Sample Collector",
            "Creature \u{2014} Troll Detective",
            "Whenever this creature attacks, you may collect evidence 3. When you do, put a +1/+1 counter on target creature you control. (To collect evidence 3, exile cards with total mana value 3 or greater from your graveyard.)",
        ),
        (
            "Waterbending Lesson",
            "Sorcery \u{2014} Lesson",
            "Draw three cards. Then discard a card unless you waterbend {2}. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)",
        ),
        (
            "Don't Make a Sound",
            "Instant",
            "Counter target spell unless its controller pays {2}. If they do, surveil 2. (Look at the top two cards of your library, then put any number of them into your graveyard and the rest on top of your library in any order.)",
        ),
    ];
    for (name, type_line, oracle_text) in cards {
        for rule in parsed_rules(name, type_line, oracle_text) {
            assert!(rule_is_executable(&rule), "{name}: {rule:#}");
        }
    }
}

const DEEP_SPAWN: &str =
    "At the beginning of your upkeep, sacrifice this creature unless you mill two cards.";

/// Deep Spawn: milling two cards keeps it; a library too small to mill
/// two cannot pay, so the sacrifice happens and nothing is milled.
#[test]
fn an_unless_mill_cost_mills_or_the_sacrifice_happens() {
    let rule = executable_rule("Deep Spawn", "Creature \u{2014} Homarid", DEEP_SPAWN, 0);

    let mut engine = setup(&[]);
    let library = engine.state.players[0].library.len();
    assert!(library >= 2, "the fixture library can pay");
    resolve(&mut engine, &rule, "source", true);
    assert!(on_battlefield(&engine, "source"), "paid: kept");
    assert_eq!(engine.state.players[0].library.len(), library - 2);
    assert_eq!(engine.state.players[0].graveyard.len(), 2);

    let mut engine = setup(&[]);
    engine.state.players[0].library.truncate(1);
    resolve(&mut engine, &rule, "source", true);
    assert!(!on_battlefield(&engine, "source"), "unpayable: sacrificed");
    assert_eq!(engine.state.players[0].library.len(), 1, "nothing milled");
}

/// Barrow Ghoul: the top creature card of the graveyard is the last one
/// that matches; a graveyard without a creature card cannot pay.
#[test]
fn the_top_matching_graveyard_card_is_exiled_as_the_cost() {
    let rule = executable_rule(
        "Barrow Ghoul",
        "Creature \u{2014} Zombie",
        "At the beginning of your upkeep, sacrifice this creature unless you exile the top creature card of your graveyard.",
        0,
    );

    let mut engine = setup(&[
        ("lower-bear", "Creature - Bear"),
        ("upper-elf", "Creature - Elf"),
        ("top-land", "Land"),
    ]);
    resolve(&mut engine, &rule, "source", true);
    assert!(on_battlefield(&engine, "source"), "paid: kept");
    assert!(in_zone(&engine.state.players[0].exile, "upper-elf"));
    assert!(in_zone(&engine.state.players[0].graveyard, "lower-bear"));
    assert!(in_zone(&engine.state.players[0].graveyard, "top-land"));

    let mut engine = setup(&[("only-land", "Land")]);
    resolve(&mut engine, &rule, "source", true);
    assert!(!on_battlefield(&engine, "source"), "unpayable: sacrificed");
    assert!(in_zone(&engine.state.players[0].graveyard, "only-land"));
}

/// Gurzigost: two graveyard cards go to the bottom of the library; a
/// declined payment leaves the graveyard alone and sacrifices the source.
#[test]
fn graveyard_cards_go_to_the_library_bottom_as_the_cost() {
    let rule = executable_rule(
        "Gurzigost",
        "Creature \u{2014} Beast",
        "At the beginning of your upkeep, sacrifice this creature unless you put two cards from your graveyard on the bottom of your library.",
        0,
    );

    let mut engine = setup(&[("first", "Land"), ("second", "Land")]);
    let library = engine.state.players[0].library.len();
    resolve(&mut engine, &rule, "source", true);
    assert!(on_battlefield(&engine, "source"), "paid: kept");
    assert!(engine.state.players[0].graveyard.is_empty());
    let after = &engine.state.players[0].library;
    assert_eq!(after.len(), library + 2);
    // The library's bottom is its first card (CR 401.1 top is last here).
    let bottom = after
        .iter()
        .take(2)
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    assert!(bottom.contains(&"first") && bottom.contains(&"second"));

    let mut engine = setup(&[("first", "Land"), ("second", "Land")]);
    resolve(&mut engine, &rule, "source", false);
    assert!(!on_battlefield(&engine, "source"), "declined: sacrificed");
    // The two cards stay, joined by the sacrificed source.
    assert!(in_zone(&engine.state.players[0].graveyard, "first"));
    assert!(in_zone(&engine.state.players[0].graveyard, "second"));
    assert_eq!(engine.state.players[0].graveyard.len(), 3);

    // One card cannot pay for two.
    let mut engine = setup(&[("first", "Land")]);
    resolve(&mut engine, &rule, "source", true);
    assert!(!on_battlefield(&engine, "source"), "unpayable: sacrificed");
}

/// Forage (CR 701.61) exiles three graveyard cards or sacrifices a Food;
/// with fewer than three cards and no Food it cannot be paid.
#[test]
fn forage_exiles_three_cards_or_sacrifices_a_food() {
    let rule = executable_rule(
        "Shared forager",
        "Creature \u{2014} Squirrel",
        "At the beginning of your upkeep, sacrifice this creature unless you forage.",
        0,
    );

    let mut engine = setup(&[("a", "Land"), ("b", "Land"), ("c", "Land")]);
    resolve(&mut engine, &rule, "source", true);
    assert!(on_battlefield(&engine, "source"), "three cards: kept");
    assert!(engine.state.players[0].graveyard.is_empty());
    assert_eq!(engine.state.players[0].exile.len(), 3);

    let mut engine = setup(&[("a", "Land"), ("b", "Land")]);
    engine.state.players[0].battlefield.push(instance(
        "food",
        0,
        definition("food", "Artifact \u{2014} Food"),
    ));
    resolve(&mut engine, &rule, "source", true);
    assert!(on_battlefield(&engine, "source"), "a Food: kept");
    assert!(!on_battlefield(&engine, "food"), "the Food was sacrificed");
    assert_eq!(engine.state.players[0].graveyard.len(), 3);

    let mut engine = setup(&[("a", "Land"), ("b", "Land")]);
    resolve(&mut engine, &rule, "source", true);
    assert!(!on_battlefield(&engine, "source"), "unpayable: sacrificed");
    // Both cards stay, joined by the sacrificed source.
    assert!(in_zone(&engine.state.players[0].graveyard, "a"));
    assert!(in_zone(&engine.state.players[0].graveyard, "b"));
    assert_eq!(engine.state.players[0].graveyard.len(), 3);
}

/// `unless ... pays. If they do, ...` runs its outcome only after the
/// payment: the declined branch keeps the guarded action alone.
#[test]
fn an_unless_outcome_runs_only_when_the_payment_was_made() {
    let rule = executable_rule(
        "Shared upkeep tax",
        "Creature \u{2014} Beast",
        "At the beginning of your upkeep, sacrifice this creature unless you mill a card. If you do, you gain 3 life.",
        0,
    );

    let mut engine = setup(&[]);
    resolve(&mut engine, &rule, "source", true);
    assert!(on_battlefield(&engine, "source"));
    assert_eq!(engine.state.players[0].life, 23, "paid: the outcome ran");

    let mut engine = setup(&[]);
    resolve(&mut engine, &rule, "source", false);
    assert!(!on_battlefield(&engine, "source"));
    assert_eq!(engine.state.players[0].life, 20, "declined: no outcome");
}

const DRAGON_SMILE: &str = "Once during each of your turns, you may pay {0} rather than pay the mana cost for a spell you cast from exile.";

/// A spell in exile, cast through `prepare_casting_routes` with one
/// ordinary declaration; the routes' declarations are returned.
fn exile_cast_declarations(engine: &GameEngine, card: &CardInstance) -> Vec<CastingDeclaration> {
    let ordinary = CastingDeclaration {
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
    };
    engine
        .prepare_casting_routes(card, "player-0", "exile", vec![ordinary], None, true)
        .expect("the exile routes are prepared")
        .into_iter()
        .flat_map(|route| route.declarations)
        .collect()
}

fn uses_alternative(declaration: &CastingDeclaration) -> bool {
    declaration
        .decisions
        .contains_key(super::super::casting_cost::STATIC_ALTERNATIVE_COST)
}

/// Dragon's Smile: the {0} cost is offered beside the ordinary cost of a
/// spell cast from exile, during its controller's turns, once each turn.
#[test]
fn a_static_exile_alternative_cost_is_optional_and_once_each_turn() {
    let rules = parsed_rules("Shared smile", "Artifact", DRAGON_SMILE);
    assert_eq!(rules[0]["modifiers"][0]["kind"], "alternativeCastingCost");
    assert_eq!(rules[0]["modifiers"][0]["sourceZone"], "exile");
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    let mut engine = test_engine(2);
    let mut smile = test_definition("smile", "Artifact");
    smile.rules = rules;
    engine.state.players[0].battlefield = vec![test_instance("smile", smile, "player-0")];
    let mut spell = test_definition("spell", "Sorcery");
    spell.mana_cost = "{3}{R}".to_string();
    let spell = test_instance("spell", spell, "player-0");
    engine.state.players[0].exile = vec![spell.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.active_player = 0;

    let declarations = exile_cast_declarations(&engine, &spell);
    assert_eq!(declarations.len(), 2, "the ordinary cost stays offered");
    let alternative = declarations
        .iter()
        .find(|declaration| uses_alternative(declaration))
        .expect("the {0} cost is offered");
    assert_eq!(alternative.decisions["withoutPayingManaCost"], true);
    assert_eq!(
        static_player_permissions::static_permission_mana_costs(&alternative.decisions),
        ["{0}"]
    );

    // Another player's turn: the window is closed.
    engine.state.active_player = 1;
    assert!(
        !exile_cast_declarations(&engine, &spell)
            .iter()
            .any(uses_alternative)
    );

    // Once each turn: a cast through it closes it for the turn.
    engine.state.active_player = 0;
    engine.record_event(
        "spellCast",
        Some("player-0".to_string()),
        Some("earlier".to_string()),
        json!({ "decisions": alternative.decisions }),
    );
    assert!(
        !exile_cast_declarations(&engine, &spell)
            .iter()
            .any(uses_alternative)
    );
}

/// The alternative cost never permits a cast: without another permission
/// the exiled spell has no casting route at all.
#[test]
fn a_static_exile_alternative_cost_does_not_permit_the_cast() {
    let mut engine = test_engine(2);
    let mut smile = test_definition("smile", "Artifact");
    smile.rules = parsed_rules("Shared smile", "Artifact", DRAGON_SMILE);
    engine.state.players[0].battlefield = vec![test_instance("smile", smile, "player-0")];
    let spell = test_instance("spell", test_definition("spell", "Sorcery"), "player-0");
    engine.state.players[0].exile = vec![spell.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.active_player = 0;
    let player = engine.state.players[0].clone();
    assert!(
        engine
            .casting_route(&player, &spell, "exile", false)
            .is_none()
    );
}

/// Toralf's Disciple: cards shuffled into a library name no position; a
/// random order admits that placement, an unordered one still refuses.
#[test]
fn a_shuffled_library_placement_needs_no_position_only_with_random_order() {
    let rules = parsed_rules(
        "Toralf's Disciple",
        "Creature \u{2014} Human Warrior",
        "Haste\nWhenever Toralf's Disciple attacks, conjure four cards named Lightning Bolt into your library, then shuffle.",
    );
    assert!(rule_is_executable(&rules[1]), "{:#}", rules[1]);
    let placement = |order: Option<Value>| {
        let mut effect = json!({
            "kind": "moveCards",
            "cards": { "kind": "decisionResult", "decisionId": "conjuredCards" },
            "to": {
                "kind": "library",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
        });
        if let Some(order) = order {
            effect["order"] = order;
        }
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [effect],
        })
    };
    assert!(rule_is_executable(&placement(Some(
        json!({ "kind": "random" })
    ))));
    assert!(!rule_is_executable(&placement(None)));
}

/// Pays with the option that asks for the objects, then answers these.
struct SetPayer {
    ids: Vec<String>,
    /// The options of each question.
    offered: Vec<usize>,
}

impl DecisionProvider for SetPayer {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.offered.push(request.options.len());
        Ok(request
            .options
            .iter()
            .position(|option| option.decisions.contains_key("costObjectSelection"))
            .expect("an option asks for the objects"))
    }

    fn choose_card_instance_ids(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        assert!(matches!(
            request.choice,
            Some(DecisionChoice::CardSelection { .. })
        ));
        self.offered.push(request.options.len());
        Ok(self.ids.clone())
    }
}

/// Resolves `rule` for `source`, paid with `ids`.
fn resolve_with_set(
    engine: &mut GameEngine,
    rule: &Value,
    ids: &[&str],
) -> (Result<(), EngineError>, Vec<usize>) {
    admit(engine);
    let stack_object = StackObject {
        id: "stack:b24".to_string(),
        controller: "player-0".to_string(),
        card: engine.state.players[0].battlefield[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(rule["kind"].as_str().unwrap_or_default().to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut payer = SetPayer {
        ids: ids.iter().map(ToString::to_string).collect(),
        offered: Vec::new(),
    };
    let resolved = engine.execute_effects(
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut payer,
    );
    (resolved, payer.offered)
}

/// Thirty-six graveyard cards make 7,140 sets of three: one option asks for
/// the cards, any three of them pay, and four do not.
#[test]
fn forage_asks_for_the_cards_of_a_large_graveyard() {
    let rule = executable_rule(
        "Shared forager",
        "Creature \u{2014} Squirrel",
        "At the beginning of your upkeep, sacrifice this creature unless you forage.",
        0,
    );
    let names = (0..36).map(|index| format!("g{index}")).collect::<Vec<_>>();
    let cards = names
        .iter()
        .map(|name| (name.as_str(), "Land"))
        .collect::<Vec<_>>();

    let mut engine = setup(&cards);
    let (resolved, offered) = resolve_with_set(&mut engine, &rule, &["g35", "g20", "g34"]);
    resolved.expect("three cards forage");
    assert_eq!(offered, [2, 64]);
    assert!(on_battlefield(&engine, "source"));
    assert_eq!(engine.state.players[0].graveyard.len(), 33);
    for id in ["g35", "g20", "g34"] {
        assert!(in_zone(&engine.state.players[0].exile, id), "{id}");
    }

    let mut engine = setup(&cards);
    let (resolved, _) = resolve_with_set(&mut engine, &rule, &["g1", "g2", "g3", "g4"]);
    assert!(resolved.is_err(), "forage exiles exactly three cards");
    assert_eq!(engine.state.players[0].graveyard.len(), 36);
}

/// Phyrexian Dreadnought beside fourteen creatures of power 2: any of the
/// sets of total power 12 or greater pays, and no smaller one.
#[test]
fn a_total_power_cost_asks_for_the_set_when_there_are_thousands() {
    let rule = executable_rule(
        "Phyrexian Dreadnought",
        "Artifact Creature \u{2014} Phyrexian Dreadnought",
        "Trample\nWhen this creature enters, sacrifice it unless you sacrifice any number of creatures with total power 12 or greater.",
        1,
    );
    let board = |creatures: usize| {
        let mut engine = setup(&[]);
        for index in 0..creatures {
            let id = format!("c{index}");
            engine.state.players[0].battlefield.push(instance(
                &id,
                0,
                definition(&id, "Creature \u{2014} Bear"),
            ));
        }
        engine
    };
    let given = ["c13", "c12", "c11", "c10", "c9", "c7", "c1"];

    let mut engine = board(14);
    let (resolved, offered) = resolve_with_set(&mut engine, &rule, &given);
    resolved.expect("a total power of 14 pays");
    assert_eq!(offered, [2, 64]);
    assert!(on_battlefield(&engine, "source"));
    assert_eq!(engine.state.players[0].battlefield.len(), 8);

    let mut engine = board(14);
    let (resolved, _) = resolve_with_set(&mut engine, &rule, &given[..5]);
    assert!(resolved.is_err(), "a total power of 10 does not pay");
    assert_eq!(engine.state.players[0].battlefield.len(), 15);

    // Few creatures: every set is an option, as before.
    let mut engine = board(6);
    resolve(&mut engine, &rule, "source", true);
    assert_eq!(engine.state.players[0].battlefield.len(), 1);
}
