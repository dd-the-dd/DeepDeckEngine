//! The four bending actions (CR 701.65b, 701.66b, 701.67c, 702.189b) as one
//! event family, and the primitives the cards around them read: the airbend
//! cast permission, a paid additional cost, mana whose spending triggers,
//! a temporary cast-zone prohibition, an added combat phase with its own
//! attackers, a trigger limited to the objects damaged this way.
use super::*;

const BENDS: [&str; 4] = ["airbend", "earthbend", "firebending", "waterbend"];

fn face(
    id: &str,
    name: &str,
    type_line: &str,
    cost: &str,
    text: &str,
    size: Option<&str>,
) -> OracleCardFace {
    OracleCardFace {
        id: id.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: (!cost.is_empty()).then(|| cost.to_string()),
        oracle_text: text.to_string(),
        power: size.map(str::to_string),
        toughness: size.map(str::to_string),
        loyalty: None,
    }
}

/// The definition the card compiler produces for one or two printed faces.
fn compiled(faces: Vec<OracleCardFace>) -> CardDefinition {
    let front = faces[0].clone();
    let transform = faces.len() > 1;
    let name = faces
        .iter()
        .map(|face| face.name.as_str())
        .collect::<Vec<_>>()
        .join(" // ");
    let compilation = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            compile_playable_card(PlayableCardInput {
                id: front
                    .name
                    .to_ascii_lowercase()
                    .replace([' ', ',', '\''], "-"),
                face_id: transform.then(|| front.id.clone()),
                is_token: false,
                is_game_piece: false,
                is_sideboard: false,
                power: front.power.clone(),
                toughness: front.toughness.clone(),
                oracle: OracleCardParseRequest {
                    card_name: name,
                    type_line: front.type_line.clone(),
                    mana_cost: front.mana_cost.clone(),
                    oracle_text: (!transform).then(|| front.oracle_text.clone()),
                    layout: Some(if transform { "transform" } else { "normal" }.to_string()),
                    faces: if transform { faces } else { Vec::new() },
                },
            })
            .expect("the card compiles")
        })
        .expect("compiler thread starts")
        .join()
        .expect("compiler thread completes");
    assert_eq!(
        compilation.engine_status, "executable",
        "{:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

fn card(name: &str, type_line: &str, cost: &str, text: &str) -> CardDefinition {
    let size = type_line.contains("Creature").then_some("4");
    compiled(vec![face("front", name, type_line, cost, text, size)])
}

fn instance(definition: &CardDefinition, id: &str, owner: &str) -> CardInstance {
    let mut card = test_instance(id, definition.clone(), owner);
    card.summoning_sick = false;
    card
}

fn creature(id: &str, owner: &str, power: &str, toughness: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature — Bear");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    definition.mana_cost = "{1}{G}".to_string();
    instance(&definition, id, owner)
}

fn pool(symbols: &str) -> Vec<FloatingMana> {
    symbols
        .chars()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect()
}

fn engine_with(
    hand: Vec<CardInstance>,
    mana: &str,
    battlefields: [Vec<CardInstance>; 2],
) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand = hand;
    engine.state.players[0].mana_pool = pool(mana);
    let [first, second] = battlefields;
    engine.state.players[0].battlefield = first;
    engine.state.players[1].battlefield = second;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn casts(engine: &GameEngine, player: usize, id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(player)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell && action.card_instance_id.as_deref() == Some(id)
        })
        .collect()
}

/// Accepts what is offered: the first option that chooses something.
struct Accept;

impl DecisionProvider for Accept {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|action| {
                action.kind == ActionKind::ChooseResolution
                    && action.decisions.values().any(|value| {
                        value.as_bool() == Some(true)
                            || value
                                .as_array()
                                .is_some_and(|values| !values.is_empty() && values[0] != "Decline")
                    })
            })
            .unwrap_or(0))
    }
}

fn cast(engine: &mut GameEngine, player: usize, id: &str, wanted: impl Fn(&LegalAction) -> bool) {
    let offered = casts(engine, player, id);
    let action = offered
        .iter()
        .find(|action| wanted(action))
        .unwrap_or_else(|| panic!("the wanted cast of {id} is offered: {offered:#?}"))
        .clone();
    engine
        .apply_priority_action(&action, &mut Accept)
        .expect("the spell is cast");
}

fn resolve_stack(engine: &mut GameEngine) {
    for _ in 0..32 {
        if engine.state.stack.is_empty() {
            return;
        }
        engine
            .resolve_top_stack(&mut Accept)
            .expect("the stack resolves");
    }
    panic!("the stack terminates");
}

fn performed(engine: &GameEngine, bend: &str) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "abilityPerformed" && event.detail["abilityId"] == bend)
        .count()
}

fn hand(engine: &GameEngine, player: usize) -> usize {
    engine.state.players[player].hand.len()
}

fn on_battlefield<'a>(engine: &'a GameEngine, id: &str) -> Option<&'a CardInstance> {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == id)
}

const AIRBEND_REMINDER: &str =
    "(Exile it. While it's exiled, its owner may cast it for {2} rather than its mana cost.)";

/// CR 701.65b, 701.66b, 701.67c, 702.189b: each kind of bend is the event,
/// and only the four kinds in one turn turn the permanent over.
#[test]
fn each_bend_draws_and_the_four_kinds_in_one_turn_transform() {
    let avatar = compiled(vec![
        face(
            "front",
            "Avatar Aang",
            "Legendary Creature — Human Avatar Ally",
            "{R}{G}{W}{U}",
            "Flying, firebending 2\nWhenever you waterbend, earthbend, firebend, or airbend, draw a card. Then if you've done all four this turn, transform Avatar Aang.",
            Some("4"),
        ),
        face(
            "back",
            "Aang, Master of Elements",
            "Legendary Creature — Avatar Ally",
            "",
            "Flying\nSpells you cast cost {W}{U}{B}{R}{G} less to cast. (This can reduce generic costs.)\nAt the beginning of each upkeep, you may transform Aang, Master of Elements. If you do, you gain 4 life, draw four cards, put four +1/+1 counters on him, and he deals 4 damage to each opponent.",
            Some("6"),
        ),
    ]);
    let mut engine = engine_with(
        vec![],
        "",
        [vec![instance(&avatar, "aang", "player-0")], vec![]],
    );
    // The same kind twice, and an opponent's bend of the missing kind.
    engine.publish_ability_signal("player-0", "airbend", None);
    engine.publish_ability_signal("player-0", "airbend", None);
    engine.publish_ability_signal("player-1", "waterbend", None);
    resolve_stack(&mut engine);
    assert_eq!(hand(&engine, 0), 2);
    for bend in ["earthbend", "firebending"] {
        engine.publish_ability_signal("player-0", bend, None);
        resolve_stack(&mut engine);
    }
    assert_eq!(hand(&engine, 0), 4);
    assert_eq!(
        engine.state.players[0].battlefield[0].definition.name,
        "Avatar Aang"
    );
    engine.publish_ability_signal("player-0", "waterbend", None);
    resolve_stack(&mut engine);
    assert_eq!(hand(&engine, 0), 5);
    assert_eq!(
        engine.state.players[0].battlefield[0].definition.name,
        "Aang, Master of Elements"
    );
}

/// CR 702.189b, 603.2: a resolved firebending trigger is a firebend.
#[test]
fn a_resolved_firebending_trigger_is_a_firebend() {
    let soldier = card(
        "Ember Soldier",
        "Creature — Human Soldier",
        "{1}{R}",
        "Firebending 2",
    );
    let mut engine = engine_with(
        vec![],
        "",
        [vec![instance(&soldier, "soldier", "player-0")], vec![]],
    );
    let source = engine.state.players[0].battlefield[0].clone();
    let rule = source
        .definition
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some("triggeredAbility"))
        .expect("firebending is a triggered ability")
        .clone();
    engine.put_triggered_ability_on_stack(&source, rule);
    resolve_stack(&mut engine);
    assert_eq!(performed(&engine, "firebending"), 1);
    assert_eq!(engine.state.players[0].mana_pool.len(), 2);
}

/// CR 701.65a: `airbend that creature` exiles it and lets its owner cast it
/// for {2}, whatever phrase names the creature.
#[test]
fn airbending_a_referenced_creature_keeps_the_cast_permission() {
    let gyatso = card(
        "Monk Gyatso",
        "Legendary Creature — Human Monk",
        "{3}{W}",
        &format!(
            "Whenever another creature you control becomes the target of a spell or ability, you may airbend that creature. {AIRBEND_REMINDER}"
        ),
    );
    let bolt = card(
        "Small Bolt",
        "Instant",
        "{R}",
        "Small Bolt deals 3 damage to target creature.",
    );
    let mut engine = engine_with(
        vec![instance(&bolt, "bolt", "player-0")],
        "R",
        [
            vec![
                instance(&gyatso, "gyatso", "player-0"),
                creature("bear", "player-0", "2", "2"),
            ],
            vec![],
        ],
    );
    cast(&mut engine, 0, "bolt", |action| {
        json!(action.targets).to_string().contains("\"bear\"")
    });
    resolve_stack(&mut engine);
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "bear"),
        "the airbent creature is in exile"
    );
    assert_eq!(performed(&engine, "airbend"), 1);
    engine.state.players[0].mana_pool = pool("CC");
    assert!(
        !casts(&engine, 0, "bear").is_empty(),
        "its owner may cast it for {{2}}"
    );
}

/// CR 701.65b: airbending nothing is not an airbend.
#[test]
fn an_airbend_without_an_object_is_no_event() {
    let gust = card(
        "Idle Gust",
        "Instant",
        "{W}",
        &format!("Airbend up to one target creature. {AIRBEND_REMINDER}"),
    );
    for (targets_bear, events) in [(false, 0), (true, 1)] {
        let mut engine = engine_with(
            vec![instance(&gust, "gust", "player-0")],
            "W",
            [vec![], vec![creature("bear", "player-1", "2", "2")]],
        );
        cast(&mut engine, 0, "gust", |action| {
            json!(action.targets).to_string().contains("\"bear\"") == targets_bear
        });
        resolve_stack(&mut engine);
        assert_eq!(performed(&engine, "airbend"), events);
        assert_eq!(on_battlefield(&engine, "bear").is_none(), targets_bear);
    }
}

/// CR 701.65a: a spell is airbent from the stack; it does not resolve, and
/// its owner may cast it for {2}. A creature is airbent the same way.
#[test]
fn a_spell_is_airbent_from_the_stack() {
    let gust = card(
        "Broad Gust",
        "Instant",
        "{W}",
        &format!("Airbend up to one target creature or spell. {AIRBEND_REMINDER}"),
    );
    let heal = card("Quick Mend", "Instant", "{W}", "You gain 1 life.");
    for airbent in ["heal", "bear"] {
        let mut engine = engine_with(
            vec![
                instance(&heal, "heal", "player-0"),
                instance(&gust, "gust", "player-0"),
            ],
            "WW",
            [vec![creature("bear", "player-0", "2", "2")], vec![]],
        );
        let life = engine.state.players[0].life;
        cast(&mut engine, 0, "heal", |_| true);
        let spell = engine.state.stack[0].id.clone();
        cast(&mut engine, 0, "gust", |action| {
            let targets = json!(action.targets).to_string();
            if airbent == "heal" {
                targets.contains(&spell)
            } else {
                targets.contains("\"bear\"")
            }
        });
        resolve_stack(&mut engine);
        assert_eq!(
            engine.state.players[0].life - life,
            i32::from(airbent != "heal")
        );
        assert_eq!(on_battlefield(&engine, "bear").is_none(), airbent == "bear");
        assert_eq!(performed(&engine, "airbend"), 1);
        engine.state.players[0].mana_pool = pool("CC");
        assert!(!casts(&engine, 0, airbent).is_empty(), "{airbent}");
    }
}

/// CR 601.2b, 701.67a-c: the paid waterbend cost is an event and a record
/// that the permanent's own entering ability reads.
#[test]
fn a_permanent_reads_whether_its_waterbend_cost_was_paid() {
    let katara = card(
        "Katara, Seeking Revenge",
        "Legendary Creature — Human Warrior Ally",
        "{3}{U/B}",
        "As an additional cost to cast this spell, you may waterbend {2}. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)\nWhen Katara enters, draw a card, then discard a card unless her additional cost was paid.\nKatara gets +1/+1 for each Lesson card in your graveyard.",
    );
    for (pays, cards) in [(false, 0), (true, 1)] {
        let mut engine = engine_with(
            vec![instance(&katara, "katara", "player-0")],
            "UCCCCC",
            [vec![], vec![]],
        );
        cast(&mut engine, 0, "katara", |action| {
            action
                .decisions
                .iter()
                .any(|(id, paid)| id.starts_with("waterbendPaid:") && paid == &json!(true))
                == pays
        });
        resolve_stack(&mut engine);
        assert!(on_battlefield(&engine, "katara").is_some());
        assert_eq!(performed(&engine, "waterbend"), usize::from(pays));
        assert_eq!(hand(&engine, 0), cards, "paid: {pays}");
    }
}

/// CR 601.2b, 608.2c: the resolving spell reads its own paid cost.
#[test]
fn a_spell_reads_whether_its_waterbend_cost_was_paid() {
    let revival = card(
        "Spirit Water Revival",
        "Sorcery",
        "{1}{U}{U}",
        "As an additional cost to cast this spell, you may waterbend {6}. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)\nDraw two cards. If this spell's additional cost was paid, instead shuffle your graveyard into your library, draw seven cards, and you have no maximum hand size for the rest of the game.\nExile Spirit Water Revival.",
    );
    for (pays, cards) in [(false, 2), (true, 7)] {
        let mut engine = engine_with(
            vec![instance(&revival, "revival", "player-0")],
            "UUCCCCCCC",
            [vec![], vec![]],
        );
        let library = &mut engine.state.players[0].library;
        for index in library.len()..10 {
            let id = format!("deep-{index}");
            library.push(instance(&test_definition(&id, "Land"), &id, "player-0"));
        }
        engine
            .admit_explicit_test_fixture_objects()
            .expect("the library is admitted");
        cast(&mut engine, 0, "revival", |action| {
            action
                .decisions
                .iter()
                .any(|(id, paid)| id.starts_with("waterbendPaid:") && paid == &json!(true))
                == pays
        });
        resolve_stack(&mut engine);
        assert_eq!(hand(&engine, 0), cards, "paid: {pays}");
        assert_eq!(engine.state.players[0].exile.len(), 1);
    }
}

/// CR 505.1, 506.1: only a spell cast in the combat phase is the event.
#[test]
fn a_spell_cast_during_combat_gives_an_experience_counter() {
    let zuko = card(
        "Zuko, Firebending Master",
        "Legendary Creature — Human Noble Ally",
        "{1}{R}",
        "First strike\nFirebending X, where X is the number of experience counters you have. (Whenever this creature attacks, add X {R}. This mana lasts until end of combat.)\nWhenever you cast a spell during combat, you get an experience counter.",
    );
    let heal = card("Quick Mend", "Instant", "{W}", "You gain 1 life.");
    for (step, triggers) in [
        (GameStep::PrecombatMain, 0),
        (GameStep::BeginningOfCombat, 1),
        (GameStep::DeclareBlockers, 1),
        (GameStep::PostcombatMain, 0),
    ] {
        let mut engine = engine_with(
            vec![instance(&heal, "heal", "player-0")],
            "W",
            [vec![instance(&zuko, "zuko", "player-0")], vec![]],
        );
        engine.state.step = step.clone();
        cast(&mut engine, 0, "heal", |_| true);
        assert_eq!(engine.state.stack.len(), 1 + triggers, "{step:?}");
    }
}

/// CR 106.6, 903.3: the mana's trigger follows the unit, and reads the
/// commander's creature types, from the pool.
#[test]
fn mana_spent_on_a_creature_of_the_commanders_type_triggers() {
    let path = card(
        "Path of Ancestry",
        "Land",
        "",
        "This land enters tapped.\n{T}: Add one mana of any color in your commander's color identity. When that mana is spent to cast a creature spell that shares a creature type with your commander, scry 1. (Look at the top card of your library. You may put that card on the bottom.)",
    );
    let mut trigger = path
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some("manaAbility"))
        .expect("a mana ability")["effects"][0]["spendRestriction"]["spentOnSpellTrigger"]
        .clone();
    assert!(!trigger.is_null(), "{:#?}", path.rules);
    trigger["sourceId"] = json!("path");
    trigger["production"] = json!(1);
    for (type_line, triggers) in [
        ("Creature — Human", 1),
        ("Creature — Bear", 0),
        ("Instant", 0),
    ] {
        let mut engine = test_commander_engine();
        for commander in &mut engine.state.players[0].command_zone {
            commander
                .definition
                .printed_rules_mut()
                .push(json!({ "kind": "rulesMarker", "colorIdentity": ["W"] }));
        }
        engine.state.step = GameStep::PrecombatMain;
        engine.state.active_player = 0;
        engine.state.priority_player = Some(0);
        engine.state.players[0].battlefield = vec![instance(&path, "path", "player-0")];
        engine.state.players[0].battlefield[0].tapped = true;
        let mut spell = test_definition("spell", type_line);
        spell.mana_cost = "{1}".to_string();
        if type_line == "Instant" {
            spell.rules = card("Quick Mend", "Instant", "{W}", "You gain 1 life.").rules;
        }
        engine.state.players[0].hand = vec![instance(&spell, "spell", "player-0")];
        engine.state.players[0].mana_pool = vec![FloatingMana {
            symbol: "W".to_string(),
            spend_restriction: Some(json!({ "spentOnSpellTrigger": trigger })),
        }];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        cast(&mut engine, 0, "spell", |_| true);
        assert_eq!(engine.state.stack.len(), 1 + triggers, "{type_line}");
    }
}

/// CR 305.6, 305.7: the lands gain the five types and their mana abilities,
/// keep their own, and only until end of turn.
#[test]
fn lands_gain_every_basic_land_type() {
    let bending = card(
        "Energybending",
        "Instant — Lesson",
        "{2}",
        "Lands you control gain all basic land types until end of turn.\nDraw a card.",
    );
    let island = instance(
        &test_definition("isle", "Basic Land — Island"),
        "isle",
        "player-0",
    );
    let theirs = instance(
        &test_definition("theirs", "Basic Land — Island"),
        "theirs",
        "player-1",
    );
    let mut engine = engine_with(
        vec![instance(&bending, "bending", "player-0")],
        "CC",
        [vec![island], vec![theirs]],
    );
    cast(&mut engine, 0, "bending", |_| true);
    resolve_stack(&mut engine);
    for subtype in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let filter = json!({ "kind": "subtypeContains", "value": subtype });
        let matches = |id| {
            engine.permanent_matches_effective_filter(
                on_battlefield(&engine, id).expect("land"),
                &filter,
            )
        };
        assert!(matches("isle"), "{subtype}");
        assert_eq!(matches("theirs"), subtype == "Island", "{subtype}");
    }
    assert_eq!(hand(&engine, 0), 1);
}

/// CR 701.66a: `that land` is the earthbent land, and the additional
/// counter depends on the cast spell.
#[test]
fn a_cast_lesson_puts_an_additional_counter_on_the_earthbent_land() {
    let toph = card(
        "Toph, Hardheaded Teacher",
        "Legendary Creature — Human Warrior Ally",
        "{2}{R}{G}",
        "When Toph enters, you may discard a card. If you do, return target instant or sorcery card from your graveyard to your hand.\nWhenever you cast a spell, earthbend 1. If that spell is a Lesson, put an additional +1/+1 counter on that land. (Target land you control becomes a 0/0 creature with haste that's still a land. Put a +1/+1 counter on it. When it dies or is exiled, return it to the battlefield tapped.)",
    );
    for (type_line, counters) in [("Instant — Lesson", 2), ("Instant", 1)] {
        let spell = card("Quick Mend", type_line, "{W}", "You gain 1 life.");
        let mut engine = engine_with(
            vec![instance(&spell, "spell", "player-0")],
            "W",
            [
                vec![
                    instance(&toph, "toph", "player-0"),
                    instance(&test_definition("land", "Land"), "land", "player-0"),
                ],
                vec![],
            ],
        );
        cast(&mut engine, 0, "spell", |_| true);
        resolve_stack(&mut engine);
        assert_eq!(
            on_battlefield(&engine, "land")
                .expect("the land")
                .counters
                .get("+1/+1"),
            Some(&counters),
            "{type_line}"
        );
        assert_eq!(performed(&engine, "earthbend"), 1);
    }
}

/// CR 500.8, 508.1c: only land creatures attack in the added combat phase,
/// and the rule leaves with that phase.
#[test]
fn only_the_named_creatures_attack_in_an_added_combat_phase() {
    let bumi = card(
        "Bumi, Unleashed",
        "Legendary Creature — Human Noble Ally",
        "{3}{R}{G}",
        "Trample\nWhen Bumi enters, earthbend 4.\nWhenever Bumi deals combat damage to a player, untap all lands you control. After this phase, there is an additional combat phase. Only land creatures can attack during that combat phase.",
    );
    let phase = bumi
        .rules
        .iter()
        .filter_map(|rule| rule["effects"].as_array())
        .flatten()
        .find(|effect| value_kind(effect) == Some("addCombatPhase"))
        .expect("the added combat phase")
        .clone();
    let filter = phase["onlyAttackers"].clone();
    assert!(!filter.is_null(), "{phase:#}");
    let animated = instance(
        &test_definition("animated", "Land Creature — Elemental"),
        "animated",
        "player-0",
    );
    let mut engine = engine_with(
        vec![],
        "",
        [
            vec![creature("bear", "player-0", "2", "2"), animated],
            vec![],
        ],
    );
    let attackers = |engine: &GameEngine| {
        engine
            .legal_attacker_actions(&BTreeSet::new())
            .into_iter()
            .filter_map(|action| action.attacker_id)
            .collect::<BTreeSet<_>>()
    };
    engine.state.step = GameStep::DeclareAttackers;
    assert_eq!(attackers(&engine).len(), 2);
    engine
        .state
        .rule_modifiers
        .push(json!({ "kind": "onlyAttackersThisCombat", "where": filter }));
    assert_eq!(attackers(&engine), BTreeSet::from(["animated".to_string()]));
}

/// CR 603.7c, 608.2c: only a creature this spell damaged, still the same
/// object, is observed; the others that die this turn are not.
#[test]
fn a_death_trigger_follows_only_the_creatures_damaged_this_way() {
    let blaze = card(
        "Reckless Blaze",
        "Sorcery — Lesson",
        "{3}{R}{R}",
        "Reckless Blaze deals 5 damage to each creature. Whenever a creature you control dealt damage this way dies this turn, add {R}.",
    );
    let mut engine = engine_with(
        vec![instance(&blaze, "blaze", "player-0")],
        "RRCCC",
        [
            vec![
                creature("bear", "player-0", "2", "2"),
                creature("giant", "player-0", "7", "7"),
            ],
            vec![creature("theirs", "player-1", "2", "2")],
        ],
    );
    cast(&mut engine, 0, "blaze", |_| true);
    engine
        .resolve_top_stack(&mut Accept)
        .expect("the damage is dealt");
    engine.check_state_based_actions();
    resolve_stack(&mut engine);
    let red = |engine: &GameEngine| {
        engine.state.players[0]
            .mana_pool
            .iter()
            .filter(|mana| mana.symbol == "R")
            .count()
    };
    assert!(on_battlefield(&engine, "bear").is_none());
    assert!(on_battlefield(&engine, "theirs").is_none());
    assert_eq!(red(&engine), 1, "only the damaged creature you control");
    // A creature that was not there dies: nothing. The survivor dies: yes.
    engine.state.players[0]
        .battlefield
        .push(creature("late", "player-0", "2", "2"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("the late creature is admitted");
    for (id, expected) in [("late", 1), ("giant", 2)] {
        engine
            .move_permanent_to_graveyard(id, "destroyed")
            .expect("the creature dies");
        resolve_stack(&mut engine);
        assert_eq!(red(&engine), expected, "{id}");
    }
}

/// CR 101.2, 611.2a: opponents cast only from their hands until the
/// controller's next turn; the airbent creatures are cast afterwards.
#[test]
fn opponents_cast_only_from_their_hands_until_your_next_turn() {
    let wrath = card(
        "Avatar's Wrath",
        "Sorcery",
        "{2}{W}{W}",
        "Choose up to one target creature, then airbend all other creatures. (Exile them. While each one is exiled, its owner may cast it for {2} rather than its mana cost.)\nUntil your next turn, your opponents can't cast spells from anywhere other than their hands.\nExile Avatar's Wrath.",
    );
    let mut engine = engine_with(
        vec![instance(&wrath, "wrath", "player-0")],
        "WWCC",
        [
            vec![creature("kept", "player-0", "2", "2")],
            vec![creature("theirs", "player-1", "2", "2")],
        ],
    );
    cast(&mut engine, 0, "wrath", |action| {
        json!(action.targets).to_string().contains("\"kept\"")
    });
    resolve_stack(&mut engine);
    assert!(on_battlefield(&engine, "kept").is_some());
    assert!(on_battlefield(&engine, "theirs").is_none());
    assert_eq!(performed(&engine, "airbend"), 1);
    let heal = card("Quick Mend", "Instant", "{W}", "You gain 1 life.");
    engine.state.players[1].hand = vec![instance(&heal, "heal", "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("the hand is admitted");
    engine.state.active_player = 1;
    engine.state.priority_player = Some(1);
    engine.state.turn_number += 1;
    engine.state.players[1].mana_pool = pool("WCC");
    assert!(!casts(&engine, 1, "heal").is_empty(), "the hand stays open");
    assert!(casts(&engine, 1, "theirs").is_empty(), "exile is closed");
    // Without the prohibition the permission itself is still there.
    engine
        .state
        .rule_modifiers
        .retain(|modifier| !modifier.to_string().contains("prohibitCastFromZones"));
    assert!(!casts(&engine, 1, "theirs").is_empty());
}

/// CR 101.4, 608.2d: each player chooses in turn order among the permanents
/// the ability's controller's opponents control, and the chosen ones leave.
#[test]
fn each_player_chooses_among_the_permanents_of_your_opponents() {
    let judgment = card(
        "Turning Judgment",
        "Sorcery",
        "{W}",
        "Starting with you, each player chooses up to one permanent with mana value 3 or greater from among permanents your opponents control. Exile those permanents.",
    );
    let big = |id: &str, owner: &str| {
        let mut card = creature(id, owner, "2", "2");
        card.definition.mana_cost = "{2}{G}".to_string();
        card
    };
    let mut engine = engine_with(
        vec![instance(&judgment, "judgment", "player-0")],
        "W",
        [
            vec![big("mine", "player-0")],
            vec![
                big("first", "player-1"),
                big("second", "player-1"),
                creature("small", "player-1", "2", "2"),
            ],
        ],
    );
    cast(&mut engine, 0, "judgment", |_| true);
    resolve_stack(&mut engine);
    assert!(
        on_battlefield(&engine, "mine").is_some(),
        "yours is no choice"
    );
    assert!(on_battlefield(&engine, "small").is_some(), "mana value 2");
    let exiled = engine.state.players[1].exile.len();
    assert!((1..=2).contains(&exiled), "{exiled}");
    for bend in BENDS {
        assert_eq!(performed(&engine, bend), 0);
    }
}
