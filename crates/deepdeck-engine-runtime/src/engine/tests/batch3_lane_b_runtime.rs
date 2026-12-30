//! Real Oracle text -> primitive IR -> engine behavior of batch 3's static
//! rules: a player stored on entry and protection from that player (CR
//! 702.16k), a stored number in a cast prohibition (CR 202.3e, 601.3e), an
//! exile until an opponent becomes the monarch (CR 610.3), card types among
//! the cards exiled with a permanent (CR 607.2a), unspent mana (CR 106.4),
//! hexproof ignored by targeting with silenced ward (CR 702.11, 702.21) and
//! permanents that can't be turned face up (CR 708.7).
use super::*;

const NEMESIS: &str = "As this creature enters, choose a player.\nThis creature has protection from the chosen player.";
const PRELATE: &str = "As this creature enters, choose a number.\nNoncreature spells with mana value equal to the chosen number can't be cast.";
const JAILER: &str = "When this creature enters, you become the monarch.\nWhen this creature enters, exile target creature an opponent controls until an opponent becomes the monarch.";
const CURATOR: &str = "As long as there are four or more card types among cards exiled with this creature, it gets +4/+4 and has trample.\n{1}: Exile target card from a graveyard.";
const VOID: &str = "Omnath gets +1/+1 for each unspent mana you have.\nIf you would lose unspent mana, that mana becomes colorless instead.\nLandfall \u{2014} Whenever a land you control enters, add {C}{C}.";
const NOWHERE: &str = "Flash\nWhen this enchantment enters, target creature an opponent controls gets -3/-3 until end of turn.\nCreatures your opponents control can be the targets of spells and abilities as though they didn't have hexproof. Ward abilities of those creatures don't trigger.";
const SCREAM: &str = "Enchant creature\nEnchanted creature loses all abilities and is a Toy artifact creature with base power and toughness 0/2 in addition to its other types.\nAs long as enchanted creature is face down, it can't be turned face up.";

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

fn permanent(id: &str, name: &str, type_line: &str, oracle: &str, player: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    definition.rules = parsed_rules(name, type_line, oracle);
    test_instance(id, definition, player)
}

/// `card` after its entry stored `value` under `decision_id`.
fn storing(mut card: CardInstance, decision_id: &str, value: &str) -> CardInstance {
    stored_choice_binding::bind_stored_choice(&mut card.definition, decision_id, value);
    card
}

fn creature(id: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Creature — Bear"), owner)
}

fn engine_with(battlefields: [Vec<CardInstance>; 2]) -> GameEngine {
    let mut engine = test_engine(2);
    let [first, second] = battlefields;
    engine.state.players[0].battlefield = first;
    engine.state.players[1].battlefield = second;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn find<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    let (player, index) = engine.permanent_position(id).expect("on the battlefield");
    &engine.state.players[player].battlefield[index]
}

/// Chooses the option that stores the wanted value and records how many
/// options were offered.
struct Stores {
    wanted: &'static str,
    offered: usize,
}
impl DecisionProvider for Stores {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.offered = request.options.len();
        request
            .options
            .iter()
            .position(|option| {
                option
                    .decisions
                    .values()
                    .any(|value| value.as_str() == Some(self.wanted))
            })
            .ok_or_else(|| EngineError::new("the wanted value is offered"))
    }
}

#[test]
fn an_entry_player_choice_offers_the_players_its_domain_names() {
    for (opponents_only, wanted, offered) in [(false, "player-0", 2), (true, "player-1", 1)] {
        let mut engine = test_engine(2);
        let mut entering = creature("entering", "player-0");
        let mut provider = Stores { wanted, offered: 0 };
        let mut decisions = BTreeMap::new();
        engine
            .choose_player_entry_decision(
                &mut entering,
                &mut provider,
                &json!({ "kind": "chooseEntryPlayer", "opponentsOnly": opponents_only }),
                "chosenPlayer",
                &mut decisions,
            )
            .expect("the player is chosen");
        assert_eq!(decisions["chosenPlayer"], json!(wanted));
        assert_eq!(provider.offered, offered);
    }
}

#[test]
fn protection_from_the_chosen_player_covers_targets_blocks_and_auras_of_that_player_only() {
    let nemesis = storing(
        permanent(
            "nemesis",
            "Nemesis",
            "Creature — Merfolk Rogue",
            NEMESIS,
            "player-0",
        ),
        "chosenPlayer",
        "player-1",
    );
    let engine = engine_with([
        vec![nemesis, creature("friend", "player-0")],
        vec![creature("foe", "player-1")],
    ]);
    let nemesis = find(&engine, "nemesis");
    let spell = test_definition("bolt", "Instant");
    assert!(!engine.permanent_is_legal_target_for_source(nemesis, "player-1", &spell));
    assert!(engine.permanent_is_legal_target_for_source(nemesis, "player-0", &spell));
    let target = TargetRef::Permanent {
        instance_id: "nemesis".to_string(),
    };
    assert!(!engine.declared_target_is_legal(TargetingSource::spell(&spell), "player-1", &target));
    assert!(engine.declared_target_is_legal(TargetingSource::spell(&spell), "player-0", &target));
    assert!(!engine.can_block(find(&engine, "foe"), nemesis));
    assert!(engine.can_block(find(&engine, "foe"), find(&engine, "friend")));
    assert!(!engine.permanent_is_protected_from_player(find(&engine, "friend"), "player-1"));
}

#[test]
fn an_unbound_chosen_player_protects_from_nobody() {
    let engine = engine_with([
        vec![permanent(
            "nemesis",
            "Nemesis",
            "Creature — Merfolk Rogue",
            NEMESIS,
            "player-0",
        )],
        Vec::new(),
    ]);
    for player in ["player-0", "player-1"] {
        assert!(!engine.permanent_is_protected_from_player(find(&engine, "nemesis"), player));
    }
}

fn spell(id: &str, type_line: &str, cost: &str) -> CardDefinition {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = cost.to_string();
    definition
}

#[test]
fn a_chosen_number_prohibits_noncreature_spells_of_that_mana_value_for_everyone() {
    let prelate = storing(
        permanent(
            "prelate",
            "Prelate",
            "Creature — Human Cleric",
            PRELATE,
            "player-0",
        ),
        "chosenNumber",
        "1",
    );
    let engine = engine_with([vec![prelate], Vec::new()]);
    for player in ["player-0", "player-1"] {
        assert!(engine.static_card_cast_prohibited(player, &spell("one", "Instant", "{U}")));
        assert!(!engine.static_card_cast_prohibited(player, &spell("two", "Instant", "{1}{U}")));
        assert!(!engine.static_card_cast_prohibited(player, &spell("elf", "Creature", "{G}")));
    }
}

/// CR 202.3e: `{X}{R}` has mana value 1 only for X = 0, so the spell may be
/// begun and only that announcement is illegal.
#[test]
fn an_announced_x_counts_in_the_prohibited_mana_value() {
    let prelate = storing(
        permanent(
            "prelate",
            "Prelate",
            "Creature — Human Cleric",
            PRELATE,
            "player-0",
        ),
        "chosenNumber",
        "1",
    );
    let engine = engine_with([vec![prelate], Vec::new()]);
    let blaze = spell("blaze", "Sorcery", "{X}{R}");
    assert!(!engine.static_card_cast_prohibited("player-1", &blaze));
    for (x, prohibited) in [(0, true), (1, false), (2, false)] {
        let decisions = BTreeMap::from([("xValue".to_string(), Value::from(x))]);
        assert_eq!(
            engine.announced_cast_prohibited("player-1", &blaze, &decisions),
            prohibited,
            "X = {x}"
        );
    }
}

/// Palace Jailer entered and both of its triggers resolved.
fn jailed() -> GameEngine {
    let mut engine = engine_with([
        vec![permanent(
            "jailer",
            "Jailer",
            "Creature — Human Soldier",
            JAILER,
            "player-0",
        )],
        vec![creature("captive", "player-1")],
    ]);
    let jailer = find(&engine, "jailer").clone();
    engine.enqueue_enter_battlefield_triggers(&jailer);
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("an entry trigger resolves");
    }
    assert!(engine.permanent_position("captive").is_none());
    engine
}

fn settle(engine: &mut GameEngine) {
    engine
        .check_state_based_actions_with_provider(Some(&mut EmeritusDecisionProvider))
        .expect("the pending returns complete");
}

#[test]
fn the_exiled_creature_returns_when_an_opponent_becomes_the_monarch() {
    let mut engine = jailed();
    engine.become_monarch("player-1");
    settle(&mut engine);
    let (player, _) = engine.permanent_position("captive").expect("it returned");
    assert_eq!(player, 1);
}

#[test]
fn neither_the_source_leaving_nor_its_controller_as_monarch_ends_the_exile() {
    let mut engine = jailed();
    engine
        .move_permanent_to_graveyard("jailer", "destroyed")
        .expect("the source leaves");
    settle(&mut engine);
    assert!(engine.permanent_position("captive").is_none());
    engine.become_monarch("player-0");
    settle(&mut engine);
    assert!(engine.permanent_position("captive").is_none());
    engine.become_monarch("player-1");
    settle(&mut engine);
    assert!(engine.permanent_position("captive").is_some());
}

/// `types` cards exiled with the Curator, plus one exiled by another source.
fn curator_with(types: &[&str]) -> GameEngine {
    let mut engine = engine_with([
        vec![
            permanent(
                "curator",
                "Curator",
                "Creature — Raccoon Scout",
                CURATOR,
                "player-0",
            ),
            creature("other", "player-0"),
        ],
        Vec::new(),
    ]);
    for (index, (type_line, source)) in types
        .iter()
        .map(|type_line| (*type_line, "curator"))
        .chain([("Battle", "other")])
        .enumerate()
    {
        let id = format!("exiled-{index}");
        let definition = test_definition(&id, type_line);
        engine.state.players[1]
            .exile
            .push(test_instance(&id, definition.clone(), "player-1"));
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let source = find(&engine, source).clone();
        engine
            .register_linked_exiled_permanent(&source, &id, false, &definition)
            .expect("the exile is linked");
    }
    engine
}

#[test]
fn four_card_types_among_the_linked_cards_turn_the_bonus_on() {
    let three = curator_with(&["Land", "Instant", "Sorcery"]);
    let four = curator_with(&["Artifact Creature", "Instant", "Sorcery"]);
    let base = three.current_power(find(&three, "curator"));
    assert!(!three.permanent_has_keyword(find(&three, "curator"), "trample"));
    assert_eq!(four.current_power(find(&four, "curator")), base + 4);
    assert!(four.permanent_has_keyword(find(&four, "curator"), "trample"));
}

#[test]
fn unspent_mana_of_the_controller_alone_raises_power_and_toughness() {
    let mut engine = engine_with([
        vec![permanent(
            "omnath",
            "Omnath",
            "Legendary Creature — Elemental",
            VOID,
            "player-0",
        )],
        Vec::new(),
    ]);
    let base = engine.current_power(find(&engine, "omnath"));
    let mana = |symbol: &str| FloatingMana {
        symbol: symbol.to_string(),
        spend_restriction: None,
    };
    engine.state.players[1].mana_pool = vec![mana("R")];
    assert_eq!(engine.current_power(find(&engine, "omnath")), base);
    engine.state.players[0].mana_pool = vec![mana("G"), mana("C"), mana("C")];
    assert_eq!(engine.current_power(find(&engine, "omnath")), base + 3);
}

/// A hexproof creature with ward {2} next to an ordinary one.
fn warded_hexproof(player: &str) -> CardInstance {
    permanent(
        "warded",
        "Warded",
        "Creature — Bear",
        "Hexproof\nWard {2}",
        player,
    )
}

#[test]
fn ignored_hexproof_and_silent_ward_concern_the_opponents_creatures() {
    let nowhere = || permanent("nowhere", "Nowhere", "Enchantment", NOWHERE, "player-0");
    let spell = test_definition("bolt", "Instant");
    let engine = engine_with([vec![nowhere()], vec![warded_hexproof("player-1")]]);
    let warded = find(&engine, "warded");
    assert!(engine.permanent_is_legal_target_for_source(warded, "player-0", &spell));
    assert!(
        engine
            .ward_costs_for_permanent(warded, "player-0")
            .is_empty()
    );

    // Without the enchantment, and for its controller's own creature.
    let engine = engine_with([Vec::new(), vec![warded_hexproof("player-1")]]);
    let warded = find(&engine, "warded");
    assert!(!engine.permanent_is_legal_target_for_source(warded, "player-0", &spell));
    assert_eq!(engine.ward_costs_for_permanent(warded, "player-0").len(), 1);
    let engine = engine_with([vec![nowhere(), warded_hexproof("player-0")], Vec::new()]);
    let warded = find(&engine, "warded");
    assert!(!engine.permanent_is_legal_target_for_source(warded, "player-1", &spell));
}

#[test]
fn an_enchanted_face_down_creature_cannot_be_turned_face_up() {
    let mut aura = permanent("scream", "Scream", "Enchantment — Aura", SCREAM, "player-0");
    aura.attached_to = Some("hidden".to_string());
    let engine = engine_with([
        vec![aura],
        vec![creature("hidden", "player-1"), creature("free", "player-1")],
    ]);
    assert!(engine.face_up_prohibited(find(&engine, "hidden")));
    assert!(!engine.face_up_prohibited(find(&engine, "free")));
}
