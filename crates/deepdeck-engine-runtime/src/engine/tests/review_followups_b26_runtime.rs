//! Batch 26 review: runtime proofs of compiled real Oracle text (Oracle text
//! -> primitive IR -> engine behavior) for readings the batch turned from
//! near-misses or known gaps into supported grammar, and for batch 25
//! follow-ups:
//! - an `up to one target` slot read by a later clause (Cavalier of Dawn's
//!   `Its controller creates`, Solitude's `That creature's controller gains
//!   life equal to its power`) acts on the chosen object's last known
//!   controller and power, and on nothing when no target was chosen;
//! - keyword costs the batch reads: `Flashback—Sacrifice three creatures.`
//!   (three distinct creatures), `Flashback—Tap an untapped white creature
//!   you control.`, and `Equip—Pay 3 life.`;
//! - Recover (CR 702.59a) from the graveyard, paid or declined.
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
        // A template keyword is one `keywordExpansion`; the engine plays
        // the rules of its definition.
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{name}: {rule:#}"))
        .collect()
}

fn permanent(id: &str, type_line: &str, controller: &str) -> CardInstance {
    let mut card = test_instance(id, test_definition(id, type_line), controller);
    card.summoning_sick = false;
    card
}

fn main_phase_engine() -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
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

/// Resolves the entry trigger `rule` of `source` with `target` (or no
/// target) chosen for its one optional slot.
fn resolve_entry_trigger(
    engine: &mut GameEngine,
    source: &CardInstance,
    rule: &Value,
    target: Option<&str>,
) {
    let slot = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("one declared target slot")
        .to_string();
    assert_eq!(
        rule["declaration"]["decisions"][0]["minimum"], 0,
        "{rule:#}"
    );
    let mut targets = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    match target {
        Some(id) => {
            targets.insert(
                slot,
                TargetRef::Permanent {
                    instance_id: id.to_string(),
                },
            );
        }
        // The committed empty selection of an optional slot (CR 601.2c).
        None => {
            decisions.insert(slot, json!([]));
        }
    }
    let stack = StackObject {
        id: format!("stack:{}", source.instance_id),
        controller: source.controller.clone(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions,
        targets,
    };
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut stack.decisions.clone(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the compiled trigger resolves");
}

fn golems(engine: &GameEngine, player: usize) -> usize {
    engine.state.players[player]
        .battlefield
        .iter()
        .filter(|card| card.definition.type_line.contains("Golem"))
        .count()
}

const CAVALIER_OF_DAWN: &str = "Vigilance\nWhen this creature enters, destroy up to one target nonland permanent. Its controller creates a 3/3 colorless Golem artifact creature token.\nWhen this creature dies, return target artifact or enchantment card from your graveyard to your hand.";

/// Cavalier of Dawn: the destroyed permanent's controller (last known, it is
/// in a graveyard by then) creates the Golem, even when the permanent was
/// not destroyed (indestructible); with no target chosen, no one does.
#[test]
fn cavalier_of_dawn_gives_the_golem_to_the_chosen_permanents_controller_only() {
    let rules = parsed_rules(
        "Cavalier of Dawn",
        "Creature \u{2014} Elemental Knight",
        "{2}{W}{W}{W}",
        CAVALIER_OF_DAWN,
    );
    let rule = rules
        .iter()
        .find(|rule| rule["event"]["kind"] == "enterBattlefield")
        .expect("the entry trigger");
    let setup = |indestructible: bool| {
        let mut engine = main_phase_engine();
        let cavalier = permanent("cavalier", "Creature - Elemental Knight", "player-0");
        let mut relic = permanent("relic", "Artifact", "player-1");
        if indestructible {
            relic.definition.rules = parsed_rules("Relic", "Artifact", "{2}", "Indestructible");
        }
        engine.state.players[0].battlefield = vec![cavalier.clone()];
        engine.state.players[1].battlefield = vec![relic];
        admit(&mut engine);
        (engine, cavalier)
    };

    let (mut engine, cavalier) = setup(false);
    resolve_entry_trigger(&mut engine, &cavalier, rule, Some("relic"));
    assert!(in_zone(&engine.state.players[1].graveyard, "relic"));
    assert_eq!(golems(&engine, 1), 1, "its controller creates the Golem");
    assert_eq!(golems(&engine, 0), 0);

    let (mut engine, cavalier) = setup(true);
    resolve_entry_trigger(&mut engine, &cavalier, rule, Some("relic"));
    assert!(in_zone(&engine.state.players[1].battlefield, "relic"));
    assert_eq!(golems(&engine, 1), 1, "an undestroyed target still counts");

    let (mut engine, cavalier) = setup(false);
    resolve_entry_trigger(&mut engine, &cavalier, rule, None);
    assert!(in_zone(&engine.state.players[1].battlefield, "relic"));
    assert_eq!(
        golems(&engine, 0) + golems(&engine, 1),
        0,
        "no target, no Golem"
    );
}

const SOLITUDE: &str = "Flash\nLifelink\nWhen this creature enters, exile up to one other target creature. That creature's controller gains life equal to its power.\nEvoke\u{2014}Exile a white card from your hand.";

/// Solitude: the exiled creature's controller gains life equal to its last
/// known power; with no target chosen, no one gains life.
#[test]
fn solitude_gains_its_targets_last_known_power_and_nothing_without_a_target() {
    let rules = parsed_rules(
        "Solitude",
        "Creature \u{2014} Elemental Incarnation",
        "{3}{W}{W}",
        SOLITUDE,
    );
    let rule = rules
        .iter()
        .find(|rule| rule["event"]["kind"] == "enterBattlefield")
        .expect("the entry trigger");
    let setup = || {
        let mut engine = main_phase_engine();
        let solitude = permanent("solitude", "Creature - Elemental Incarnation", "player-0");
        let mut giant = permanent("giant", "Creature - Giant", "player-1");
        giant.definition.power = Some("5".to_string());
        giant.definition.toughness = Some("5".to_string());
        engine.state.players[0].battlefield = vec![solitude.clone()];
        engine.state.players[1].battlefield = vec![giant];
        admit(&mut engine);
        (engine, solitude)
    };

    let (mut engine, solitude) = setup();
    resolve_entry_trigger(&mut engine, &solitude, rule, Some("giant"));
    assert!(in_zone(&engine.state.players[1].exile, "giant"));
    assert_eq!(engine.state.players[1].life, 25, "its last known power");
    assert_eq!(engine.state.players[0].life, 20);

    let (mut engine, solitude) = setup();
    resolve_entry_trigger(&mut engine, &solitude, rule, None);
    assert!(in_zone(&engine.state.players[1].battlefield, "giant"));
    assert_eq!(engine.state.players[0].life, 20);
    assert_eq!(engine.state.players[1].life, 20);
}

/// The legal casts of `card_id` from player 0's graveyard.
fn graveyard_casts(engine: &GameEngine, card_id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(card_id)
        })
        .collect()
}

/// Dread Return: `Flashback—Sacrifice three creatures.` Each part chooses a
/// distinct creature (CR 601.2h): with two creatures there is no cast, with
/// three the cast sacrifices all three.
#[test]
fn flashback_sacrifice_three_creatures_sacrifices_three_distinct_creatures() {
    let rules = parsed_rules(
        "Dread Return",
        "Sorcery",
        "{2}{B}{B}",
        "Return target creature card from your graveyard to the battlefield.\nFlashback\u{2014}Sacrifice three creatures. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
    );
    let setup = |creatures: usize| {
        let mut engine = main_phase_engine();
        let mut definition = test_definition("dread-return", "Sorcery");
        definition.mana_cost = "{2}{B}{B}".to_string();
        definition.rules = rules.clone();
        engine.state.players[0].graveyard = vec![
            test_instance("dread-return", definition, "player-0"),
            permanent("buried", "Creature - Zombie", "player-0"),
        ];
        engine.state.players[0].battlefield = (0..creatures)
            .map(|index| permanent(&format!("fodder-{index}"), "Creature - Rat", "player-0"))
            .collect();
        admit(&mut engine);
        engine
    };

    assert!(graveyard_casts(&setup(2), "dread-return").is_empty());

    let mut engine = setup(3);
    let casts = graveyard_casts(&engine, "dread-return");
    assert!(!casts.is_empty(), "three creatures pay the flashback cost");
    engine
        .apply_priority_action(&casts[0], &mut RandomAi::seeded(26))
        .expect("the flashback cast is paid");
    for index in 0..3 {
        assert!(
            in_zone(
                &engine.state.players[0].graveyard,
                &format!("fodder-{index}")
            ),
            "fodder-{index} was sacrificed"
        );
    }
    assert!(
        engine
            .state
            .stack
            .iter()
            .any(|object| object.card.instance_id == "dread-return")
    );
}

/// Prismatic Strands' cost, `Flashback—Tap an untapped white creature you
/// control.`, on a supported spell body (the card's color-choice prevention
/// sentence is still refused): only an untapped white creature of the caster
/// pays it, and casting taps it.
#[test]
fn flashback_tap_cost_taps_an_untapped_white_creature_of_the_caster() {
    let rules = parsed_rules(
        "Strands Probe",
        "Instant",
        "{2}{W}",
        "You gain 2 life.\nFlashback\u{2014}Tap an untapped white creature you control. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
    );
    let setup = |white: bool, tapped: bool| {
        let mut engine = main_phase_engine();
        let mut definition = test_definition("strands", "Instant");
        definition.mana_cost = "{2}{W}".to_string();
        definition.rules = rules.clone();
        engine.state.players[0].graveyard = vec![test_instance("strands", definition, "player-0")];
        let mut knight = permanent("knight", "Creature - Knight", "player-0");
        knight.definition.mana_cost = if white { "{W}" } else { "{R}" }.to_string();
        knight.tapped = tapped;
        engine.state.players[0].battlefield = vec![knight];
        // An opponent's untapped white creature never pays it.
        let mut theirs = permanent("their-knight", "Creature - Knight", "player-1");
        theirs.definition.mana_cost = "{W}".to_string();
        engine.state.players[1].battlefield = vec![theirs];
        admit(&mut engine);
        engine
    };

    assert!(graveyard_casts(&setup(false, false), "strands").is_empty());
    assert!(graveyard_casts(&setup(true, true), "strands").is_empty());

    let mut engine = setup(true, false);
    let casts = graveyard_casts(&engine, "strands");
    assert!(!casts.is_empty(), "the untapped white creature pays it");
    engine
        .apply_priority_action(&casts[0], &mut RandomAi::seeded(26))
        .expect("the flashback cast is paid");
    assert!(engine.state.players[0].battlefield[0].tapped);
    assert!(!engine.state.players[1].battlefield[0].tapped);
    assert!(
        engine
            .state
            .stack
            .iter()
            .any(|object| object.card.instance_id == "strands")
    );
    // The tapped creature paid the cost; it is no target of the spell.
    engine
        .resolve_top_stack(&mut RandomAi::seeded(27))
        .expect("the flashback spell resolves");
    assert_eq!(engine.state.players[0].life, 22);
    assert!(in_zone(&engine.state.players[0].exile, "strands"));
}

/// `Equip—Pay 3 life.` The equip activation pays 3 life (CR 702.6a, 119.4).
#[test]
fn equip_life_cost_pays_the_life_and_attaches() {
    let rules = parsed_rules(
        "Probe Lash",
        "Artifact \u{2014} Equipment",
        "{1}",
        "Equipped creature gets +1/+1.\nEquip\u{2014}Pay 3 life.",
    );
    let mut engine = main_phase_engine();
    let mut equipment = test_definition("lash", "Artifact - Equipment");
    equipment.rules = rules;
    engine.state.players[0].battlefield = vec![
        test_instance("lash", equipment, "player-0"),
        permanent("bearer", "Creature - Bear", "player-0"),
    ];
    admit(&mut engine);
    let equips = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("lash")
        })
        .collect::<Vec<_>>();
    assert!(!equips.is_empty(), "the equip ability is activatable");
    engine
        .apply_priority_action(&equips[0], &mut RandomAi::seeded(26))
        .expect("the equip cost is paid");
    assert_eq!(engine.state.players[0].life, 17, "3 life is paid");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(27))
        .expect("the equip ability resolves");
    assert_eq!(
        engine.state.players[0].battlefield[0]
            .attached_to
            .as_deref(),
        Some("bearer")
    );
}

/// Accepts or declines every optional resolution payment.
struct Answer(bool);
impl DecisionProvider for Answer {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let wanted = if self.0 {
            ActionKind::ChooseResolution
        } else {
            ActionKind::DeclinePayment
        };
        if let Some(index) = request
            .options
            .iter()
            .position(|option| option.kind == wanted)
        {
            return Ok(index);
        }
        let declines = |option: &LegalAction| {
            option.label.contains("Decline")
                || option
                    .decisions
                    .values()
                    .any(|value| *value == json!(["Decline"]) || *value == json!(false))
        };
        if request.options.iter().any(declines) {
            return Ok(request
                .options
                .iter()
                .position(|option| declines(option) != self.0)
                .unwrap_or(0));
        }
        EmeritusDecisionProvider.choose(state, request)
    }
}

/// Recover (CR 702.59a): when a creature is put into its owner's graveyard
/// from the battlefield, the card in that graveyard returns to its hand if
/// the cost is paid and is exiled otherwise.
#[test]
fn recover_returns_the_card_when_paid_and_exiles_it_when_declined() {
    let rules = parsed_rules(
        "Probe Recovery",
        "Sorcery",
        "{1}{B}",
        "You gain 2 life.\nRecover {1}{B} (When a creature is put into your graveyard from the battlefield, you may pay {1}{B}. If you do, return this card from your graveyard to your hand. Otherwise, exile this card.)",
    );
    let destroy = parsed_rules(
        "Probe Removal",
        "Instant",
        "{B}",
        "Destroy target creature.",
    )
    .into_iter()
    .find(|rule| rule["kind"] == "spellAbility")
    .expect("a spell rule");
    let run = |pay: bool| {
        let mut engine = main_phase_engine();
        let mut definition = test_definition("recovery", "Sorcery");
        definition.mana_cost = "{1}{B}".to_string();
        definition.rules = rules.clone();
        engine.state.players[0].graveyard = vec![test_instance("recovery", definition, "player-0")];
        engine.state.players[0].battlefield =
            vec![permanent("victim", "Creature - Bear", "player-0")];
        engine.state.players[0].mana_pool = ["B", "B"]
            .into_iter()
            .map(|symbol| FloatingMana {
                symbol: symbol.to_string(),
                spend_restriction: None,
            })
            .collect();
        admit(&mut engine);
        let slot = destroy["declaration"]["decisions"][0]["id"]
            .as_str()
            .expect("the declared creature")
            .to_string();
        let spell = StackObject {
            id: "stack:removal".to_string(),
            controller: "player-1".to_string(),
            card: test_instance("removal", test_definition("removal", "Instant"), "player-1"),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("spellAbility".to_string()),
            ability_rule: Some(destroy.clone()),
            decisions: BTreeMap::new(),
            targets: BTreeMap::from([(
                slot,
                TargetRef::Permanent {
                    instance_id: "victim".to_string(),
                },
            )]),
        };
        execute_effects_at_resolution_start(
            &mut engine,
            &destroy["effects"],
            &spell,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the creature is destroyed");
        assert!(in_zone(&engine.state.players[0].graveyard, "victim"));
        assert_eq!(
            engine.state.stack.len(),
            1,
            "Recover triggers from the graveyard"
        );
        engine
            .resolve_top_stack(&mut Answer(pay))
            .expect("the Recover trigger resolves");
        engine
    };

    let paid = run(true);
    assert!(in_zone(&paid.state.players[0].hand, "recovery"));
    assert!(
        paid.state.players[0].mana_pool.is_empty(),
        "{{1}}{{B}} was paid"
    );

    let declined = run(false);
    assert!(in_zone(&declined.state.players[0].exile, "recovery"));
    assert!(!in_zone(&declined.state.players[0].hand, "recovery"));
    assert_eq!(declined.state.players[0].mana_pool.len(), 2);
}
