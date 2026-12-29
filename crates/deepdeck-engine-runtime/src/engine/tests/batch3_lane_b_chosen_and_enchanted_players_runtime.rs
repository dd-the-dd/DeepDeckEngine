//! Real Oracle text -> primitive IR -> engine behavior of batch 3's chosen
//! and enchanted players: a stored player read by steps, counts and damage
//! (CR 607.2d), a number typed on entry or picked at random, an Aura that
//! enchants a player (CR 303.4, 702.5d) and replaces that player's graveyard
//! moves (CR 614.6), a spell put into its owner's library (CR 400.3), hand
//! cards drawn this turn paid for one by one (CR 119.4) and the pregame
//! action of a player who does not start (CR 103.6).
use super::*;

const RACK: &str = "As this artifact enters, choose an opponent.\nAt the beginning of the chosen player's upkeep, this artifact deals X damage to that player, where X is 3 minus the number of cards in their hand.";
const VISE: &str = "As this artifact enters, choose an opponent.\nAt the beginning of the chosen player's upkeep, this artifact deals X damage to that player, where X is the number of cards in their hand minus 4.";
const NYXATHID: &str = "As this creature enters, choose an opponent.\nThis creature gets -1/-1 for each card in the chosen player's hand.";
const DOLL: &str = "Indestructible\nAs this creature enters, choose a player.\nWhenever this creature is dealt damage, it deals that much damage to the chosen player.\n{T}: This creature deals 1 damage to itself.";
const PRELATE: &str = "As this creature enters, choose a number.\nNoncreature spells with mana value equal to the chosen number can't be cast.";
const TALION: &str = "Flying\nAs Talion enters, choose a number between 1 and 10.\nWhenever an opponent casts a spell with mana value, power, or toughness equal to the chosen number, that player loses 2 life and you draw a card.";
const HAKTOS: &str = "Haktos attacks each combat if able.\nAs Haktos enters, choose 2, 3, or 4 at random.\nHaktos has protection from each mana value other than the chosen number.";
const WHEEL: &str = "Enchant player\nIf a card would be put into enchanted player's graveyard from anywhere, instead that card is revealed and put on the bottom of that player's library.";
const TOME: &str =
    "Enchant player\nAt the beginning of enchanted player's upkeep, that player mills two cards.";
const GUST: &str = "Choose target spell or permanent that's red or green. Its owner puts it on their choice of the top or bottom of their library.";
const LIBRARY: &str = "At the beginning of your draw step, you may draw two additional cards. If you do, choose two cards in your hand drawn this turn. For each of those cards, pay 4 life or put the card on top of your library.";
const CAVERNS: &str = "If this card is in your opening hand and you're not the starting player, you may begin the game with Gemstone Caverns on the battlefield with a luck counter on it. If you do, exile a card from your hand.\n{T}: Add {C}. If Gemstone Caverns has a luck counter on it, instead add one mana of any color.";

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}{W}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.diagnostics
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn permanent(id: &str, name: &str, type_line: &str, oracle: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    definition.rules = parsed_rules(name, type_line, oracle);
    test_instance(id, definition, "player-0")
}

fn storing(mut card: CardInstance, decision_id: &str, value: &str) -> CardInstance {
    stored_choice_binding::bind_stored_choice(&mut card.definition, decision_id, value);
    card
}

/// `card` controlled by player-0, both hands and graveyards empty.
fn engine_with(card: CardInstance) -> GameEngine {
    let mut engine = test_engine(2);
    for player in &mut engine.state.players {
        player.hand.clear();
    }
    engine.state.players[0].battlefield = vec![card];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn give_hand(engine: &mut GameEngine, player: usize, count: usize) {
    let owner = engine.state.players[player].id.clone();
    engine.state.players[player].hand = (0..count)
        .map(|index| {
            let id = format!("{owner}-hand-{index}");
            test_instance(&id, test_definition(&id, "Instant"), &owner)
        })
        .collect();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn find<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    let (player, index) = engine.permanent_position(id).expect("on the battlefield");
    &engine.state.players[player].battlefield[index]
}

/// The upkeep of `player` begins and every trigger resolves.
fn upkeep_of(engine: &mut GameEngine, player: usize) {
    engine.state.active_player = player;
    engine.enqueue_step_triggers("upkeep");
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the upkeep trigger resolves");
    }
}

#[test]
fn a_chosen_players_upkeep_measures_that_players_hand() {
    // (card, cards in hand, damage): the difference is never negative.
    for (text, cards, damage) in [
        (RACK, 1, 2),
        (RACK, 0, 3),
        (RACK, 5, 0),
        (VISE, 6, 2),
        (VISE, 3, 0),
    ] {
        let mut engine = engine_with(storing(
            permanent("source", "Source", "Artifact", text),
            "chosenPlayer",
            "player-1",
        ));
        give_hand(&mut engine, 1, cards);
        give_hand(&mut engine, 0, 7);
        let before = engine.state.players[1].life;
        upkeep_of(&mut engine, 1);
        assert_eq!(engine.state.players[1].life, before - damage, "{cards}");
        assert_eq!(engine.state.players[0].life, 20);
    }
}

#[test]
fn another_players_upkeep_is_not_the_chosen_players() {
    let mut engine = engine_with(storing(
        permanent("source", "Source", "Artifact", RACK),
        "chosenPlayer",
        "player-1",
    ));
    upkeep_of(&mut engine, 0);
    assert_eq!(engine.state.players[0].life, 20);
    assert_eq!(engine.state.players[1].life, 20);
}

#[test]
fn a_static_change_counts_the_chosen_players_hand_only() {
    let mut nyxathid = permanent("nyxathid", "Nyxathid", "Creature — Elemental", NYXATHID);
    nyxathid.definition.power = Some("7".to_string());
    nyxathid.definition.toughness = Some("7".to_string());
    let mut engine = engine_with(storing(nyxathid, "chosenPlayer", "player-1"));
    give_hand(&mut engine, 0, 5);
    assert_eq!(engine.current_power(find(&engine, "nyxathid")), 7);
    give_hand(&mut engine, 1, 3);
    assert_eq!(engine.current_power(find(&engine, "nyxathid")), 4);
}

#[test]
fn damage_dealt_to_the_source_is_dealt_to_the_chosen_player() {
    for (chosen, index) in [("player-0", 0), ("player-1", 1)] {
        let mut engine = engine_with(storing(
            permanent("doll", "Doll", "Artifact Creature — Construct", DOLL),
            "chosenPlayer",
            chosen,
        ));
        engine
            .deal_damage_amount_with_kind_and_origin(
                TargetRef::Permanent {
                    instance_id: "doll".to_string(),
                },
                5,
                "doll",
                false,
                QuantityOrigin::Effect,
                None,
            )
            .expect("the damage is dealt");
        while !engine.state.stack.is_empty() {
            engine
                .resolve_top_stack(&mut EmeritusDecisionProvider)
                .expect("the trigger resolves");
        }
        assert_eq!(engine.state.players[index].life, 15);
        assert_eq!(engine.state.players[1 - index].life, 20);
        assert!(engine.permanent_position("doll").is_some());
    }
}

/// Types one number and records the range it was offered.
struct TypesNumber {
    number: i32,
    bounds: Option<(i32, i32)>,
}

impl DecisionProvider for TypesNumber {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new("a number is typed, never an option"))
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        self.bounds = decision_number_bounds(request);
        Ok(self.number)
    }
}

/// The number stored on entry by the card's own entry rule.
fn chosen_number(
    name: &str,
    oracle: &str,
    provider: &mut dyn DecisionProvider,
) -> Result<String, EngineError> {
    fn entry_choice(value: &Value) -> Option<&Value> {
        if value_kind(value) == Some("chooseEntryNumber") {
            return Some(value);
        }
        match value {
            Value::Array(items) => items.iter().find_map(entry_choice),
            Value::Object(fields) => fields.values().find_map(entry_choice),
            _ => None,
        }
    }
    let rules = parsed_rules(name, "Creature — Human", oracle);
    let choice = rules
        .iter()
        .find_map(entry_choice)
        .expect("a number is chosen on entry");
    let mut engine = test_engine(2);
    let mut entering = test_instance(
        "entering",
        test_definition("entering", "Creature — Human"),
        "player-0",
    );
    let mut decisions = BTreeMap::new();
    engine.choose_number_entry_decision(
        &mut entering,
        provider,
        choice,
        "chosenNumber",
        &mut decisions,
    )?;
    Ok(decisions["chosenNumber"]
        .as_str()
        .expect("the number is stored")
        .to_string())
}

#[test]
fn an_unbounded_number_choice_accepts_any_integer_a_player_types() {
    let mut provider = TypesNumber {
        number: 1_000,
        bounds: None,
    };
    assert_eq!(
        chosen_number("Prelate", PRELATE, &mut provider).expect("chosen"),
        "1000"
    );
    assert_eq!(provider.bounds, Some((0, i32::MAX)));
}

#[test]
fn a_stated_number_range_is_the_offered_range() {
    let mut provider = TypesNumber {
        number: 10,
        bounds: None,
    };
    assert_eq!(
        chosen_number("Talion", TALION, &mut provider).expect("chosen"),
        "10"
    );
    assert_eq!(provider.bounds, Some((1, 10)));
    let mut outside = TypesNumber {
        number: 11,
        bounds: None,
    };
    assert!(chosen_number("Talion", TALION, &mut outside).is_err());
}

#[test]
fn a_number_chosen_at_random_asks_no_player() {
    struct Nobody;
    impl DecisionProvider for Nobody {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Err(EngineError::new("no player chooses"))
        }
    }
    let number = chosen_number("Haktos", HAKTOS, &mut Nobody).expect("the game picks a number");
    assert!(["2", "3", "4"].contains(&number.as_str()), "{number}");
}

#[test]
fn a_chosen_number_is_compared_with_each_listed_characteristic() {
    let spell = |cost: &str, stats: Option<(&str, &str)>| {
        let mut definition = test_definition(
            "cast",
            if stats.is_some() {
                "Creature — Bear"
            } else {
                "Sorcery"
            },
        );
        definition.mana_cost = cost.to_string();
        if let Some((power, toughness)) = stats {
            definition.power = Some(power.to_string());
            definition.toughness = Some(toughness.to_string());
        }
        definition
    };
    for (caster, definition, triggers) in [
        ("player-1", spell("{2}{U}", None), true),
        ("player-1", spell("{G}", Some(("3", "1"))), true),
        ("player-1", spell("{G}", Some(("1", "3"))), true),
        // All three are 3: the ability still triggers once.
        ("player-1", spell("{2}{G}", Some(("3", "3"))), true),
        ("player-1", spell("{1}{G}", Some(("2", "2"))), false),
        ("player-0", spell("{2}{U}", None), false),
    ] {
        let mut engine = engine_with(storing(
            permanent("talion", "Talion", "Legendary Creature — Faerie", TALION),
            "chosenNumber",
            "3",
        ));
        engine.enqueue_spell_cast_triggers(caster, &definition, &BTreeMap::new());
        assert_eq!(engine.state.stack.len(), usize::from(triggers));
        while !engine.state.stack.is_empty() {
            engine
                .resolve_top_stack(&mut EmeritusDecisionProvider)
                .expect("the trigger resolves");
        }
        let lost = if triggers { 2 } else { 0 };
        assert_eq!(engine.state.players[1].life, 20 - lost);
        assert_eq!(engine.state.players[0].hand.len(), usize::from(triggers));
    }
}

#[test]
fn protection_from_the_other_mana_values_spares_the_chosen_one() {
    let engine = engine_with(storing(
        permanent(
            "haktos",
            "Haktos",
            "Legendary Creature — Human Warrior",
            HAKTOS,
        ),
        "chosenNumber",
        "3",
    ));
    for (cost, legal) in [("{R}", false), ("{2}{R}", true), ("{3}{R}", false)] {
        let mut spell = test_definition("spell", "Instant");
        spell.mana_cost = cost.to_string();
        assert_eq!(
            engine.permanent_is_legal_target_for_source(
                find(&engine, "haktos"),
                "player-1",
                &spell
            ),
            legal,
            "{cost}"
        );
    }
}

fn enchanting(name: &str, oracle: &str, player: &str) -> CardInstance {
    let mut aura = permanent("aura", name, "Enchantment — Aura", oracle);
    aura.attached_to = Some(player.to_string());
    aura
}

#[test]
fn the_enchanted_players_cards_go_to_the_bottom_of_their_library_instead() {
    let mut engine = engine_with(enchanting("Wheel", WHEEL, "player-1"));
    let cards = |engine: &GameEngine, player: usize| engine.state.players[player].library.len();
    let (own, enchanted) = (cards(&engine, 0), cards(&engine, 1));
    let top = engine.state.players[1]
        .library
        .last()
        .expect("a library card")
        .instance_id
        .clone();
    for player in ["player-0", "player-1"] {
        engine.mill_cards(player, 1, None).expect("the card moves");
    }
    assert_eq!(cards(&engine, 0), own - 1);
    assert_eq!(engine.state.players[0].graveyard.len(), 1);
    assert_eq!(cards(&engine, 1), enchanted);
    assert!(engine.state.players[1].graveyard.is_empty());
    assert_eq!(engine.state.players[1].library[0].instance_id, top);
}

#[test]
fn an_aura_enchanting_a_player_stays_attached_until_that_player_is_no_legal_host() {
    let mut engine = engine_with(enchanting("Wheel", WHEEL, "player-1"));
    assert!(engine.illegally_attached_auras().is_empty());
    engine.state.rule_modifiers.push(json!({
        "kind": "protectionFromEverything", "playerId": "player-1",
    }));
    assert_eq!(engine.illegally_attached_auras(), ["aura"]);
    let engine = engine_with(enchanting("Wheel", WHEEL, "nobody"));
    assert_eq!(engine.illegally_attached_auras(), ["aura"]);
}

#[test]
fn the_enchanted_players_upkeep_acts_on_that_player() {
    let mut engine = engine_with(enchanting("Tome", TOME, "player-1"));
    upkeep_of(&mut engine, 0);
    assert!(engine.state.players[0].graveyard.is_empty());
    assert!(engine.state.players[1].graveyard.is_empty());
    upkeep_of(&mut engine, 1);
    assert!(engine.state.players[0].graveyard.is_empty());
    assert_eq!(engine.state.players[1].graveyard.len(), 2);
}

/// Picks the option whose label or value is `wanted`; every asked player is
/// recorded.
struct Picks {
    wanted: &'static str,
    asked: Vec<String>,
}

impl DecisionProvider for Picks {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.asked.push(request.player_id.clone());
        request
            .options
            .iter()
            .position(|option| {
                option
                    .decisions
                    .values()
                    .any(|value| value == &json!([self.wanted]))
            })
            .ok_or_else(|| EngineError::new("the wanted option is offered"))
    }
}

/// Resolves the Gust on `target` and returns the players asked.
fn gust(engine: &mut GameEngine, target: TargetRef, wanted: &'static str) -> Vec<String> {
    let rule = parsed_rules("Gust", "Instant", GUST).remove(0);
    let target_id = rule["declaration"]["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|decision| value_kind(decision) == Some("chooseTargets"))
        .and_then(|decision| decision["id"].as_str())
        .expect("a declared target")
        .to_string();
    let stack_object = StackObject {
        id: "stack:gust".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("gust", test_definition("gust", "Instant"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(target_id, target)]),
    };
    let mut provider = Picks {
        wanted,
        asked: Vec::new(),
    };
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut provider,
    )
    .expect("the move resolves");
    provider.asked
}

fn red_spell() -> StackObject {
    let mut definition = test_definition("red-spell", "Sorcery");
    definition.mana_cost = "{R}".to_string();
    StackObject {
        id: "stack:red-spell".to_string(),
        controller: "player-1".to_string(),
        card: test_instance("red-spell", definition, "player-1"),
        cant_be_countered: true,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// CR 701.6: the spell is moved, not countered, so `can't be countered`
/// does not protect it; its owner picks the end of the library.
#[test]
fn a_targeted_spell_goes_to_the_library_end_its_owner_chooses() {
    for wanted in ["top", "bottom"] {
        let mut engine = test_engine(2);
        engine.state.stack.push(red_spell());
        let asked = gust(
            &mut engine,
            TargetRef::StackObject {
                stack_id: "stack:red-spell".to_string(),
            },
            wanted,
        );
        assert_eq!(asked, ["player-1"]);
        assert!(engine.state.stack.is_empty());
        let library = &engine.state.players[1].library;
        let moved = if wanted == "top" {
            library.last()
        } else {
            library.first()
        };
        assert_eq!(moved.expect("a card").instance_id, "red-spell");
        assert!(engine.state.players[1].graveyard.is_empty());
    }
}

#[test]
fn a_targeted_permanent_goes_to_the_same_library() {
    let mut definition = test_definition("ogre", "Creature — Ogre");
    definition.mana_cost = "{R}".to_string();
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![test_instance("ogre", definition, "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    gust(
        &mut engine,
        TargetRef::Permanent {
            instance_id: "ogre".to_string(),
        },
        "top",
    );
    assert!(engine.permanent_position("ogre").is_none());
    let library = &engine.state.players[1].library;
    assert_eq!(library.last().expect("a card").instance_id, "ogre");
}

/// Draws, then pays for the first `paid` cards decided on.
struct LibraryChoices {
    draws: bool,
    paid: usize,
    payments: usize,
}

impl DecisionProvider for LibraryChoices {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.options.len() == 1 {
            return Ok(0);
        }
        let labels = request
            .options
            .iter()
            .map(|option| option.label.to_ascii_lowercase())
            .collect::<Vec<_>>();
        let position = |accept: bool| {
            labels.iter().position(|label| {
                let declines = ["decline", "don't", "do not", "not ", "no "]
                    .iter()
                    .any(|word| label.contains(word));
                declines != accept
            })
        };
        if labels.iter().any(|label| label.contains("pay 4 life")) {
            self.payments += 1;
            let accept = self.payments <= self.paid;
            return labels
                .iter()
                .position(|label| label.contains("pay 4 life") == accept)
                .ok_or_else(|| EngineError::new("the payment can be answered"));
        }
        if request.choice.is_some() {
            return Ok(0);
        }
        position(self.draws).ok_or_else(|| EngineError::new("the draw can be answered"))
    }
}

/// player-0 drew one card this turn beside an older one, then their draw
/// step begins with the enchantment.
fn draw_step(life: i32, mut provider: LibraryChoices) -> GameEngine {
    let mut engine = engine_with(permanent("sylvan", "Library", "Enchantment", LIBRARY));
    engine.state.players[0].life = life;
    give_hand(&mut engine, 0, 1);
    engine.state.active_player = 0;
    engine.enqueue_step_triggers("draw");
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut provider)
            .expect("the draw step trigger resolves");
    }
    engine
}

#[test]
fn each_chosen_card_drawn_this_turn_costs_life_or_returns_to_the_library() {
    for (paid, life, hand) in [(2, 12, 3), (1, 16, 2), (0, 20, 1)] {
        let engine = draw_step(
            20,
            LibraryChoices {
                draws: true,
                paid,
                payments: 0,
            },
        );
        let player = &engine.state.players[0];
        assert_eq!((player.life, player.hand.len()), (life, hand));
        // The card that was already in hand was not drawn this turn.
        assert!(
            player
                .hand
                .iter()
                .any(|card| card.instance_id == "player-0-hand-0")
        );
        assert_eq!(player.library.len(), draw_free_library() - paid);
    }
}

/// The library before the draw step.
fn draw_free_library() -> usize {
    test_engine(2).state.players[0].library.len()
}

#[test]
fn declining_the_draw_chooses_and_moves_nothing() {
    let engine = draw_step(
        20,
        LibraryChoices {
            draws: false,
            paid: 2,
            payments: 0,
        },
    );
    let player = &engine.state.players[0];
    assert_eq!((player.life, player.hand.len()), (20, 1));
    assert_eq!(player.library.len(), draw_free_library());
}

/// CR 119.4: with 5 life only one payment of 4 is possible.
#[test]
fn life_that_cannot_be_paid_puts_the_card_back() {
    let engine = draw_step(
        5,
        LibraryChoices {
            draws: true,
            paid: 2,
            payments: 0,
        },
    );
    let player = &engine.state.players[0];
    assert_eq!((player.life, player.hand.len()), (1, 2));
}

/// Accepts the offered pregame action and counts the offers.
struct Begins {
    offers: usize,
}

impl DecisionProvider for Begins {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let accepted = request.options.iter().position(|option| {
            ["performOpeningHandAction", "beginOnBattlefield"]
                .iter()
                .any(|key| option.decisions.get(*key) == Some(&Value::Bool(true)))
        });
        self.offers += usize::from(accepted.is_some());
        Ok(accepted.unwrap_or(0))
    }
}

#[test]
fn only_a_player_who_does_not_start_may_begin_with_the_land_and_its_counter() {
    for (holder, allowed) in [(1, true), (0, false)] {
        let mut engine = test_engine(2);
        engine.starting_player = 0;
        for player in &mut engine.state.players {
            player.hand.clear();
        }
        let owner = format!("player-{holder}");
        let mut definition = test_definition("Gemstone Caverns", "Legendary Land");
        definition.rules = parsed_rules("Gemstone Caverns", "Legendary Land", CAVERNS);
        engine.state.players[holder].hand = vec![
            test_instance("caverns", definition, &owner),
            test_instance("other", test_definition("other", "Instant"), &owner),
        ];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut provider = Begins { offers: 0 };
        engine
            .run_pregame_actions(&mut provider)
            .expect("pregame actions run");
        assert_eq!(provider.offers, usize::from(allowed));
        let player = &engine.state.players[holder];
        assert_eq!(player.battlefield.len(), usize::from(allowed));
        if allowed {
            let land = find(&engine, "caverns");
            assert_eq!(land.counters.get("luck"), Some(&1));
            assert!(player.hand.is_empty());
            assert_eq!(player.exile.len(), 1);
        } else {
            assert_eq!(player.hand.len(), 2);
        }
    }
}
