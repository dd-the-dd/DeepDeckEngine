//! Batch 26 review blockers: runtime proofs (Oracle text -> primitive IR ->
//! engine behavior) for the readings the batch accepted:
//! - prowl and freerunning read the creature types the source had as it
//!   dealt combat damage (CR 702.76a, 603.10a): changeling counts, a
//!   type-overwritten Rogue does not;
//! - harmonize taps a creature as part of the total cost (CR 702.180b); that
//!   creature can't also pay mana for the same cast;
//! - sneak (CR 702.190) and beam me up (CR 702.196) return a creature as
//!   part of the cost; sneak grants instant timing only during the declare
//!   blockers step and its permanent enters tapped and attacking;
//! - the `{Q}` untap cost (CR 107.6), a multi-part equip cost, the excess
//!   damage rider (CR 120.4a) and an affected object's color count.
use super::*;

fn parsed_rules(name: &str, type_line: &str, cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(cost.to_string()),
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
        "{name}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{name}: {rule:#}"))
        .collect()
}

fn card(id: &str, type_line: &str, cost: &str, rules: Vec<Value>) -> CardDefinition {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = cost.to_string();
    definition.rules = rules;
    definition
}

fn permanent(id: &str, type_line: &str, controller: &str) -> CardInstance {
    let mut card = test_instance(id, test_definition(id, type_line), controller);
    card.summoning_sick = false;
    card
}

fn land(id: &str, type_line: &str, symbol: &str) -> CardInstance {
    let mut land = mana_source(id, type_line, symbol, None);
    land.summoning_sick = false;
    land
}

fn engine_at(step: GameStep) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = step;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    for player in &mut engine.state.players {
        player.battlefield.clear();
        player.graveyard.clear();
        player.hand.clear();
        player.exile.clear();
    }
    engine
}

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn in_zone(cards: &[CardInstance], id: &str) -> bool {
    cards.iter().any(|card| card.instance_id == id)
}

fn live(engine: &GameEngine, id: &str) -> CardInstance {
    let (player, index) = engine
        .permanent_position(id)
        .expect("permanent on the battlefield");
    engine.state.players[player].battlefield[index].clone()
}

struct FirstOption;
impl DecisionProvider for FirstOption {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
}

/// The legal casts of `card_id` by player 0.
fn casts(engine: &GameEngine, card_id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(card_id)
        })
        .collect()
}

fn activations(engine: &GameEngine, card_id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some(card_id)
        })
        .collect()
}

fn on_stack(engine: &GameEngine, card_id: &str) -> bool {
    engine
        .state
        .stack
        .iter()
        .any(|object| object.card.instance_id == card_id)
}

const FROGIFY: &str = "Enchant creature\nEnchanted creature loses all abilities and is a blue Frog creature with base power and toughness 1/1. (It loses all other card types and creature types.)";

/// The way a damage source is set up before it deals combat damage.
#[derive(Clone, Copy, Debug)]
enum Source {
    Printed(&'static str),
    Changeling,
    Commander,
    Frogified(&'static str),
}

/// A hand spell with a damage-history alternative cost; two Swamps pay only
/// that cost. `source` deals 2 combat damage to player 1 first when given.
fn history_cost_engine(
    spell: (&str, &str, &str, &str),
    source: Option<Source>,
    frogify_after_damage: bool,
) -> GameEngine {
    let (name, type_line, cost, text) = spell;
    let rules = parsed_rules(name, type_line, cost, text);
    let mut engine = engine_at(GameStep::PostcombatMain);
    engine.state.players[0].hand = vec![test_instance(
        "spell",
        card("spell", type_line, cost, rules),
        "player-0",
    )];
    engine.state.players[0].battlefield = vec![
        land("swamp-0", "Basic Land - Swamp", "{B}"),
        land("swamp-1", "Basic Land - Swamp", "{B}"),
    ];
    let Some(source) = source else {
        admit(&mut engine);
        return engine;
    };
    let mut attacker = match source {
        Source::Printed(type_line) | Source::Frogified(type_line) => {
            permanent("attacker", type_line, "player-0")
        }
        Source::Changeling => {
            let mut changeling = permanent("attacker", "Creature - Shapeshifter", "player-0");
            changeling.definition.rules = parsed_rules(
                "Probe Changeling",
                "Creature \u{2014} Shapeshifter",
                "{1}",
                "Changeling (This card is every creature type.)",
            );
            changeling
        }
        Source::Commander => permanent("attacker", "Creature - Human", "player-0"),
    };
    attacker.definition.is_commander = matches!(source, Source::Commander);
    engine.state.players[0].battlefield.push(attacker);
    let frogify = || {
        let mut aura = test_instance(
            "frogify",
            card(
                "frogify",
                "Enchantment - Aura",
                "{U}",
                parsed_rules("Frogify", "Enchantment \u{2014} Aura", "{1}{U}", FROGIFY),
            ),
            "player-1",
        );
        aura.attached_to = Some("attacker".to_string());
        aura
    };
    if matches!(source, Source::Frogified(_)) && !frogify_after_damage {
        engine.state.players[1].battlefield.push(frogify());
    }
    admit(&mut engine);
    engine
        .deal_damage_amount_with_kind_and_origin(
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            2,
            "attacker",
            true,
            QuantityOrigin::Effect,
            None,
        )
        .expect("combat damage is dealt");
    assert_eq!(engine.state.players[1].life, 18);
    if frogify_after_damage {
        engine.state.players[1].battlefield.push(frogify());
        admit(&mut engine);
    }
    engine
}

const PROWL_INSTANT: (&str, &str, &str, &str) = (
    "Generic Prowl Instant",
    "Kindred Instant \u{2014} Rogue",
    "{2}{B}",
    "Prowl {B} (You may cast this for its prowl cost if you dealt combat damage to a player this turn with a Rogue.)\nDraw a card.",
);

const FREERUNNING_SORCERY: (&str, &str, &str, &str) = (
    "Generic Freerunning Spell",
    "Sorcery",
    "{3}{B}",
    "Freerunning {1}{B} (You may cast this spell for its freerunning cost if you dealt combat damage to a player this turn with an Assassin or commander.)\nDraw a card.",
);

/// Prowl reads the source's creature types as it dealt the damage: a
/// printed Rogue and a changeling count; a Rogue made only a Frog before
/// the damage does not, and one made a Frog after it still does.
#[test]
fn prowl_reads_the_creature_types_the_source_had_as_it_dealt_damage() {
    for (source, after, allowed) in [
        (None, false, false),
        (
            Some(Source::Printed("Creature - Goblin Rogue")),
            false,
            true,
        ),
        (Some(Source::Printed("Creature - Goblin")), false, false),
        (Some(Source::Changeling), false, true),
        (
            Some(Source::Frogified("Creature - Goblin Rogue")),
            false,
            false,
        ),
        (
            Some(Source::Frogified("Creature - Goblin Rogue")),
            true,
            true,
        ),
    ] {
        let mut engine = history_cost_engine(PROWL_INSTANT, source, after);
        let offered = casts(&engine, "spell");
        assert_eq!(
            !offered.is_empty(),
            allowed,
            "{source:?} (frogified after damage: {after})"
        );
        if allowed {
            engine
                .apply_priority_action(&offered[0], &mut FirstOption)
                .expect("the prowl cast is paid");
            assert!(on_stack(&engine, "spell"));
        }
    }
}

/// Freerunning: an Assassin (changeling) or a commander counts; another
/// creature does not.
#[test]
fn freerunning_counts_an_assassin_or_a_commander_source() {
    for (source, allowed) in [
        (Source::Printed("Creature - Human Assassin"), true),
        (Source::Changeling, true),
        (Source::Commander, true),
        (Source::Printed("Creature - Human Rogue"), false),
        (Source::Frogified("Creature - Human Assassin"), false),
    ] {
        let engine = history_cost_engine(FREERUNNING_SORCERY, Some(source), false);
        assert_eq!(!casts(&engine, "spell").is_empty(), allowed, "{source:?}");
    }
}

const HARMONIZE: &str = "Harmonize {4}{G} (You may cast this card from your graveyard for its harmonize cost. You may tap a creature you control to reduce that cost by {X}, where X is its power. Then exile this spell.)\nDraw a card.";

/// Harmonize {4}{G}: tapping a creature reduces the cost by its power, and
/// that creature is part of the cost, so it can't also tap for mana
/// (CR 702.180b). Three Forests and a 1/1 mana Elf cast nothing: tapping the
/// Elf leaves {3}{G}, which needs the Elf's mana too.
#[test]
fn harmonize_reserves_the_tapped_creature_from_mana_payment() {
    let rules = parsed_rules("Generic Harmonize Sorcery", "Sorcery", "{4}{G}", HARMONIZE);
    let setup = |with_bear: bool| {
        let mut engine = engine_at(GameStep::PrecombatMain);
        engine.state.players[0].graveyard = vec![test_instance(
            "harmonize",
            card("harmonize", "Sorcery", "{4}{G}", rules.clone()),
            "player-0",
        )];
        let mut elf = land("elf", "Creature - Elf Druid", "{G}");
        elf.definition.power = Some("1".to_string());
        elf.definition.toughness = Some("1".to_string());
        engine.state.players[0].battlefield = vec![
            land("forest-0", "Basic Land - Forest", "{G}"),
            land("forest-1", "Basic Land - Forest", "{G}"),
            land("forest-2", "Basic Land - Forest", "{G}"),
            elf,
        ];
        if with_bear {
            engine.state.players[0].battlefield.push(permanent(
                "bear",
                "Creature - Bear",
                "player-0",
            ));
        }
        admit(&mut engine);
        engine
    };

    assert!(
        casts(&setup(false), "harmonize").is_empty(),
        "no payment reuses the creature tapped for harmonize"
    );

    // The 2/2 Bear leaves {2}{G}: three Forests, or two and the Elf.
    let mut engine = setup(true);
    let offered = casts(&engine, "harmonize");
    assert!(!offered.is_empty());
    for action in &offered {
        assert_eq!(
            action.decisions.get("harmonizeTap"),
            Some(&json!("bear")),
            "only the Bear's tap reduces enough: {:?}",
            action.decisions
        );
    }
    engine
        .apply_priority_action(&offered[0], &mut FirstOption)
        .expect("the harmonize cast is paid");
    assert!(live(&engine, "bear").tapped);
    assert!(on_stack(&engine, "harmonize"));
}

const SNEAK_SORCERY: &str = "Sneak {B} (You may cast this spell for {B} if you also return an unblocked attacker you control to hand during the declare blockers step.)\nDraw a card.";
const SNEAK_CREATURE: &str = "Sneak {B} (You may cast this spell for {B} if you also return an unblocked attacker you control to hand during the declare blockers step. It enters tapped and attacking.)\nFlying";

fn sneak_engine(step: GameStep, type_line: &str, text: &str) -> GameEngine {
    let rules = parsed_rules("Generic Sneak Card", type_line, "{2}{B}", text);
    let mut engine = engine_at(step);
    engine.state.players[0].hand = vec![test_instance(
        "sneak",
        card("sneak", type_line, "{2}{B}", rules),
        "player-0",
    )];
    let mut bear = permanent("bear", "Creature - Bear", "player-0");
    bear.flags.insert("attacking".to_string(), true);
    bear.tapped = true;
    engine.state.players[0].battlefield = vec![bear, land("swamp", "Basic Land - Swamp", "{B}")];
    engine.state.combat.attackers = vec![DeclaredAttacker {
        attacker_id: "bear".to_string(),
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    }];
    admit(&mut engine);
    engine
}

/// Sneak on a sorcery: castable for {B} at instant timing during the
/// declare blockers step only, returning the unblocked attacker.
#[test]
fn sneak_casts_a_sorcery_during_declare_blockers_by_returning_an_attacker() {
    assert!(
        casts(
            &sneak_engine(GameStep::DeclareAttackers, "Sorcery", SNEAK_SORCERY),
            "sneak"
        )
        .is_empty()
    );
    let mut engine = sneak_engine(GameStep::DeclareBlockers, "Sorcery", SNEAK_SORCERY);
    let offered = casts(&engine, "sneak");
    assert!(!offered.is_empty(), "sneak grants instant timing");
    engine
        .apply_priority_action(&offered[0], &mut FirstOption)
        .expect("the sneak cast is paid");
    assert!(in_zone(&engine.state.players[0].hand, "bear"));
    assert!(on_stack(&engine, "sneak"));
}

/// Sneak on a creature: it enters tapped and attacking the defender the
/// returned creature was attacking (CR 702.190b).
#[test]
fn sneak_creature_enters_tapped_and_attacking_the_returned_attackers_defender() {
    let mut engine = sneak_engine(
        GameStep::DeclareBlockers,
        "Creature \u{2014} Ninja",
        SNEAK_CREATURE,
    );
    let offered = casts(&engine, "sneak");
    assert!(!offered.is_empty());
    engine
        .apply_priority_action(&offered[0], &mut FirstOption)
        .expect("the sneak cast is paid");
    assert!(in_zone(&engine.state.players[0].hand, "bear"));
    engine
        .resolve_top_stack(&mut FirstOption)
        .expect("the creature spell resolves");
    let entered = live(&engine, "sneak");
    assert!(entered.tapped);
    assert_eq!(entered.flags.get("attacking"), Some(&true));
    let attack = engine
        .state
        .combat
        .attackers
        .iter()
        .find(|attacker| attacker.attacker_id == "sneak")
        .expect("the creature is attacking");
    assert_eq!(attack.defending_player_id, "player-1");
}

/// Harmonize and beam me up reuse the graveyard-cast ability type of
/// flashback (CR 702.180a, 702.196a) but are not flashback (CR 702.34a): a
/// `has flashback` query (CR 702.34) answers only a card with flashback,
/// and each keyword answers its own name.
#[test]
fn harmonize_and_beam_me_up_do_not_answer_has_flashback() {
    let flashback = card(
        "flashback",
        "Sorcery",
        "{1}{U}",
        parsed_rules(
            "Generic Flashback Sorcery",
            "Sorcery",
            "{1}{U}",
            "Draw a card.
Flashback {2}{U} (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
        ),
    );
    let harmonize = card(
        "harmonize",
        "Sorcery",
        "{4}{G}",
        parsed_rules("Generic Harmonize Sorcery", "Sorcery", "{4}{G}", HARMONIZE),
    );
    let beam = card(
        "beam",
        "Sorcery",
        "{2}{W}",
        parsed_rules("Generic Beam Sorcery", "Sorcery", "{2}{W}", BEAM_ME_UP),
    );
    assert!(has_keyword(&flashback, "flashback"));
    assert!(!has_keyword(&harmonize, "flashback"));
    assert!(!has_keyword(&beam, "flashback"));
    assert!(has_keyword(&harmonize, "harmonize"));
    assert!(has_keyword(&beam, "beamMeUp"));
    assert_eq!(keyword_count(&harmonize, "flashback"), 0);
    let filter = json!({ "kind": "hasKeyword", "value": "flashback" });
    for (definition, expected) in [(&flashback, true), (&harmonize, false), (&beam, false)] {
        assert_eq!(
            matches_card_filter(definition, &filter),
            expected,
            "{}",
            definition.id
        );
    }
}

const BEAM_ME_UP: &str = "Beam me up {2}{W} (You may cast this card from your graveyard for {2}{W} if you also return a creature you control to its owner's hand. Then exile this spell.)\nDraw a card.";

/// Beam me up: cast from the graveyard for its cost plus returning a
/// creature to its owner's hand; with no creature there is no cast.
#[test]
fn beam_me_up_returns_a_creature_and_casts_from_the_graveyard() {
    let rules = parsed_rules("Generic Beam Source", "Instant", "{2}{W}{W}", BEAM_ME_UP);
    let setup = |creature: bool| {
        let mut engine = engine_at(GameStep::PrecombatMain);
        engine.state.players[0].graveyard = vec![test_instance(
            "beam",
            card("beam", "Instant", "{2}{W}{W}", rules.clone()),
            "player-0",
        )];
        engine.state.players[0].battlefield = (0..3)
            .map(|index| land(&format!("plains-{index}"), "Basic Land - Plains", "{W}"))
            .collect();
        if creature {
            engine.state.players[0].battlefield.push(permanent(
                "bear",
                "Creature - Bear",
                "player-0",
            ));
        }
        admit(&mut engine);
        engine
    };
    assert!(casts(&setup(false), "beam").is_empty());
    let mut engine = setup(true);
    let offered = casts(&engine, "beam");
    assert!(!offered.is_empty());
    engine
        .apply_priority_action(&offered[0], &mut FirstOption)
        .expect("the beam me up cast is paid");
    assert!(in_zone(&engine.state.players[0].hand, "bear"));
    assert!(on_stack(&engine, "beam"));
    engine
        .resolve_top_stack(&mut FirstOption)
        .expect("the spell resolves");
    assert!(in_zone(&engine.state.players[0].exile, "beam"));
}

/// `{Q}` (CR 107.6): the ability is activatable only while its source is
/// tapped and not summoning sick (CR 302.6); paying it untaps the source.
#[test]
fn untap_symbol_cost_untaps_a_tapped_source() {
    let rules = parsed_rules(
        "Probe Untapper",
        "Creature \u{2014} Human",
        "{1}",
        "{Q}: You gain 1 life. ({Q} is the untap symbol.)",
    );
    let setup = |tapped: bool, sick: bool| {
        let mut engine = engine_at(GameStep::PrecombatMain);
        let mut untapper = test_instance(
            "untapper",
            card("untapper", "Creature - Human", "{1}", rules.clone()),
            "player-0",
        );
        untapper.tapped = tapped;
        untapper.summoning_sick = sick;
        engine.state.players[0].battlefield = vec![untapper];
        admit(&mut engine);
        engine
    };
    assert!(activations(&setup(false, false), "untapper").is_empty());
    assert!(activations(&setup(true, true), "untapper").is_empty());
    let mut engine = setup(true, false);
    let offered = activations(&engine, "untapper");
    assert!(!offered.is_empty());
    engine
        .apply_priority_action(&offered[0], &mut FirstOption)
        .expect("the untap cost is paid");
    assert!(!live(&engine, "untapper").tapped);
    engine
        .resolve_top_stack(&mut FirstOption)
        .expect("the ability resolves");
    assert_eq!(engine.state.players[0].life, 21);
}

/// `Equip—{1}, Pay 2 life.`: both parts are paid, then the Equipment
/// attaches.
#[test]
fn multi_part_equip_cost_pays_mana_and_life() {
    let rules = parsed_rules(
        "Probe Blade",
        "Artifact \u{2014} Equipment",
        "{1}",
        "Equipped creature gets +1/+1.\nEquip\u{2014}{1}, Pay 2 life.",
    );
    let mut engine = engine_at(GameStep::PrecombatMain);
    engine.state.players[0].battlefield = vec![
        test_instance(
            "blade",
            card("blade", "Artifact - Equipment", "{1}", rules.clone()),
            "player-0",
        ),
        permanent("bearer", "Creature - Bear", "player-0"),
        land("swamp", "Basic Land - Swamp", "{B}"),
    ];
    admit(&mut engine);
    let offered = activations(&engine, "blade");
    assert!(!offered.is_empty());
    engine
        .apply_priority_action(&offered[0], &mut FirstOption)
        .expect("the equip cost is paid");
    assert_eq!(engine.state.players[0].life, 18);
    assert!(live(&engine, "swamp").tapped, "{{1}} was paid");
    engine
        .resolve_top_stack(&mut FirstOption)
        .expect("the equip ability resolves");
    assert_eq!(
        live(&engine, "blade").attached_to.as_deref(),
        Some("bearer")
    );
    // CR 119.4: 2 life pays 2 life; 1 life does not.
    for (life, payable) in [(2, true), (1, false)] {
        let mut engine = engine_at(GameStep::PrecombatMain);
        engine.state.players[0].life = life;
        engine.state.players[0].battlefield = vec![
            test_instance(
                "blade",
                card("blade", "Artifact - Equipment", "{1}", rules.clone()),
                "player-0",
            ),
            permanent("bearer", "Creature - Bear", "player-0"),
            land("swamp", "Basic Land - Swamp", "{B}"),
        ];
        admit(&mut engine);
        assert_eq!(
            !activations(&engine, "blade").is_empty(),
            payable,
            "{life} life"
        );
    }
}

/// Probe Blast (5 damage to target creature, excess to its controller)
/// resolved against a creature of `toughness`, with `controller_permanents`
/// on the caster's battlefield.
fn resolve_excess_blast(toughness: &str, controller_permanents: Vec<CardInstance>) -> GameEngine {
    let blast = parsed_rules(
        "Probe Blast",
        "Instant",
        "{2}{R}",
        "Probe Blast deals 5 damage to target creature. Excess damage is dealt to that creature's controller instead.",
    )
    .into_iter()
    .find(|rule| rule["kind"] == "spellAbility")
    .expect("a spell rule");
    let mut engine = engine_at(GameStep::PrecombatMain);
    let mut victim = permanent("victim", "Creature - Giant", "player-1");
    victim.definition.toughness = Some(toughness.to_string());
    engine.state.players[1].battlefield = vec![victim];
    engine.state.players[0].battlefield = controller_permanents;
    admit(&mut engine);
    let slot = blast["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("the declared creature")
        .to_string();
    let spell = StackObject {
        id: "stack:blast".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("blast", test_definition("blast", "Instant"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(blast.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            slot,
            TargetRef::Permanent {
                instance_id: "victim".to_string(),
            },
        )]),
    };
    // The resolving spell is on the stack: it is the damage source whose
    // controller a `source you control` replacement reads (CR 120.4b).
    engine.state.stack.push(spell.clone());
    execute_effects_at_resolution_start(
        &mut engine,
        &blast["effects"],
        &spell,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut FirstOption,
    )
    .expect("the damage is dealt");
    engine
}

/// `Excess damage is dealt to that creature's controller instead.`
/// (CR 120.4a): the creature is dealt lethal damage, its controller the
/// rest; with no excess the player is dealt nothing.
#[test]
fn excess_damage_rider_deals_the_rest_to_the_creatures_controller() {
    let engine = resolve_excess_blast("2", Vec::new());
    assert_eq!(engine.state.players[1].life, 17, "3 excess damage");
    assert_eq!(live(&engine, "victim").damage_marked, 2);
    let engine = resolve_excess_blast("7", Vec::new());
    assert_eq!(engine.state.players[1].life, 20, "no excess");
    assert_eq!(live(&engine, "victim").damage_marked, 5);
}

/// CR 120.4a then 120.4b: the excess split is fixed first, from the
/// unmodified damage and lethal damage, and replacement effects then modify
/// each part. Under Fiery Emancipation, 5 damage to a toughness-2 creature
/// splits 2 / 3 and is then tripled to 6 / 9; tripling first would split
/// 15 into 2 / 13 instead.
#[test]
fn excess_damage_split_precedes_damage_replacement() {
    let tripler = {
        let rules = parsed_rules(
            "Fiery Emancipation",
            "Enchantment",
            "{3}{R}{R}{R}",
            "If a source you control would deal damage to a permanent or player, it deals triple that damage to that permanent or player instead.",
        );
        let mut tripler = permanent("tripler", "Enchantment", "player-0");
        tripler.definition = card("tripler", "Enchantment", "{3}{R}{R}{R}", rules).into();
        tripler
    };
    let engine = resolve_excess_blast("2", vec![tripler]);
    assert_eq!(
        live(&engine, "victim").damage_marked,
        6,
        "the lethal part (2) is tripled"
    );
    assert_eq!(
        engine.state.players[1].life, 11,
        "the excess part (3) is tripled, not the excess of the tripled total"
    );
}

/// Knight of New Alara: each other multicolored creature you control gets
/// +1/+1 for each of its own colors.
#[test]
fn knight_of_new_alara_counts_each_affected_creatures_colors() {
    let rules = parsed_rules(
        "Knight of New Alara",
        "Creature \u{2014} Human Knight",
        "{G}{W}",
        "Each other multicolored creature you control gets +1/+1 for each of its colors.",
    );
    let mut engine = engine_at(GameStep::PrecombatMain);
    let colored = |id: &str, cost: &str, controller: &str| {
        let mut creature = permanent(id, "Creature - Bear", controller);
        creature.definition.mana_cost = cost.to_string();
        creature
    };
    engine.state.players[0].battlefield = vec![
        test_instance(
            "knight",
            card("knight", "Creature - Human Knight", "{G}{W}", rules),
            "player-0",
        ),
        colored("three", "{W}{U}{B}", "player-0"),
        colored("mono", "{G}{G}", "player-0"),
    ];
    engine.state.players[1].battlefield = vec![colored("theirs", "{R}{G}", "player-1")];
    admit(&mut engine);
    let power = |id: &str| engine.current_power(&live(&engine, id));
    assert_eq!(power("three"), 5);
    assert_eq!(power("mono"), 2);
    assert_eq!(power("theirs"), 2);
    assert_eq!(power("knight"), 2, "other creatures only");
}
