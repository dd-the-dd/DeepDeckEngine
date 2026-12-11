//! Cost and activation frame: costs the parser composes from the shared
//! payment grammar are paid by the engine. A Ward dash cost is a resolution
//! cost program the targeting player pays (CR 702.21a); `pay life equal to`
//! is evaluated against the warded permanent; an Echo dash cost is the
//! controller's resolution payment (CR 702.30a); `another` keeps the source
//! out of a counter-removal distribution; `−X` announces X bounded by
//! loyalty (CR 606.4, 107.3a). Helpers are local so the module runs alone.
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
        power: creature.then(|| "3".to_string()),
        rules: Vec::new(),
        toughness: creature.then(|| "3".to_string()),
        type_line: type_line.to_string(),
    }
}

fn instance(id: &str, owner: &str, definition: CardDefinition) -> CardInstance {
    let mut card = card_instance(owner, &definition, 0);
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
        29,
    )
    .expect("test setup is valid");
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    for player in &mut engine.state.players {
        player.battlefield.clear();
        player.graveyard.clear();
    }
    engine
}

/// Every canonical rule the parser emits for `text`, each executable.
fn parsed_rules(type_line: &str, text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Cost Frame Source".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .iter()
        .map(|ability| {
            let rule = ability.rule.clone().expect("canonical rule");
            assert!(rule_is_executable(&rule), "{rule:#}");
            rule
        })
        .collect()
}

/// Admits every hand-built object the way the game admits them: the
/// battlefield, hand and graveyard cards, and the cards on the stack.
fn admit(engine: &mut GameEngine) {
    fn admit_cards(engine: &mut GameEngine, cards: &mut [CardInstance]) {
        for card in cards {
            if GameEngine::tracked_zone_identity(card).is_none() {
                engine
                    .assign_new_object_incarnation(card)
                    .expect("admit test object");
            }
        }
    }
    for index in 0..engine.state.players.len() {
        let mut battlefield = std::mem::take(&mut engine.state.players[index].battlefield);
        admit_cards(engine, &mut battlefield);
        engine.state.players[index].battlefield = battlefield;
        let mut hand = std::mem::take(&mut engine.state.players[index].hand);
        admit_cards(engine, &mut hand);
        engine.state.players[index].hand = hand;
        let mut graveyard = std::mem::take(&mut engine.state.players[index].graveyard);
        admit_cards(engine, &mut graveyard);
        engine.state.players[index].graveyard = graveyard;
    }
    let mut stack = std::mem::take(&mut engine.state.stack);
    for object in &mut stack {
        admit_cards(engine, std::slice::from_mut(&mut object.card));
    }
    engine.state.stack = stack;
}

/// Pays every offered resolution cost.
struct Pay;
impl DecisionProvider for Pay {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|option| option.kind == ActionKind::ChooseResolution)
            .unwrap_or(0))
    }
}

/// Declines every resolution cost.
struct Decline;
impl DecisionProvider for Decline {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|option| option.kind == ActionKind::DeclinePayment)
            .unwrap_or(0))
    }
}

/// Player 1 controls a permanent with the parsed Ward text; player 0's spell
/// targets it, so the Ward trigger is on the stack above the spell.
fn targeted_ward_engine(ward_text: &str) -> GameEngine {
    let mut engine = self::engine();
    let mut warded = definition("warded", "Creature - Avatar");
    warded.rules = parsed_rules("Creature - Avatar", ward_text);
    engine.state.players[1].battlefield = vec![instance("warded", "player-1", warded)];
    let spell = instance(
        "targeting-spell",
        "player-0",
        definition("targeting-spell", "Instant"),
    );
    let targets = BTreeMap::from([(
        "targetPermanent".to_string(),
        TargetRef::Permanent {
            instance_id: "warded".to_string(),
        },
    )]);
    engine.state.stack.push(StackObject {
        id: "stack:targeting-spell".to_string(),
        controller: "player-0".to_string(),
        card: spell,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: targets.clone(),
    });
    admit(&mut engine);
    engine
        .enqueue_targeting_triggers("stack:targeting-spell", &targets)
        .expect("the parsed Ward cost is a supported targeting cost");
    assert_eq!(
        engine.state.stack.len(),
        2,
        "the Ward trigger is on the stack"
    );
    engine
}

#[test]
fn ward_life_equal_to_power_is_evaluated_on_the_warded_permanent() {
    let mut engine = targeted_ward_engine("Ward—Pay life equal to this creature's power.");
    engine
        .resolve_top_stack(&mut Pay)
        .expect("the targeting player pays life equal to the warded power");
    assert_eq!(engine.state.players[0].life, 17, "power 3 is paid");
    assert_eq!(engine.state.stack.len(), 1, "the spell is not countered");

    let mut engine = targeted_ward_engine("Ward—Pay life equal to this creature's power.");
    engine
        .resolve_top_stack(&mut Decline)
        .expect("declining counters the spell");
    assert_eq!(engine.state.players[0].life, 20);
    assert!(engine.state.stack.is_empty(), "the spell is countered");
}

#[test]
fn ward_cost_sequence_is_paid_entirely_by_the_targeting_player() {
    // `Ward—Sacrifice a creature and pay 2 life.`: both parts or neither.
    let text = "Ward—Sacrifice a creature and pay 2 life.";
    let mut engine = targeted_ward_engine(text);
    engine
        .resolve_top_stack(&mut Pay)
        .expect("no creature: the sequence cannot be paid");
    assert_eq!(engine.state.players[0].life, 20, "no partial life payment");
    assert!(engine.state.stack.is_empty(), "an unpaid Ward counters");

    let mut engine = targeted_ward_engine(text);
    engine.state.players[0].battlefield = vec![instance(
        "fodder",
        "player-0",
        definition("fodder", "Creature - Goblin"),
    )];
    admit(&mut engine);
    engine
        .resolve_top_stack(&mut Pay)
        .expect("the targeting player sacrifices and pays life");
    assert_eq!(engine.state.players[0].life, 18);
    assert!(engine.state.players[0].battlefield.is_empty());
    assert_eq!(engine.state.stack.len(), 1, "the spell is not countered");
}

#[test]
fn ward_discard_cost_is_paid_from_the_targeting_players_hand() {
    // `Ward—Discard a card.`: the targeting player discards, or the spell
    // is countered; an empty hand cannot pay.
    let text = "Ward\u{2014}Discard a card.";
    let with_hand = |cards: usize| {
        let mut engine = targeted_ward_engine(text);
        engine.state.players[0].hand = (0..cards)
            .map(|index| {
                let id = format!("spare-{index}");
                instance(&id, "player-0", definition(&id, "Sorcery"))
            })
            .collect();
        admit(&mut engine);
        engine
    };

    let mut engine = with_hand(0);
    engine
        .resolve_top_stack(&mut Pay)
        .expect("an empty hand cannot pay");
    assert!(engine.state.stack.is_empty(), "an unpaid Ward counters");

    let mut engine = with_hand(1);
    engine
        .resolve_top_stack(&mut Pay)
        .expect("the targeting player discards");
    assert!(engine.state.players[0].hand.is_empty());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "spare-0")
    );
    assert_eq!(engine.state.stack.len(), 1, "the spell is not countered");

    let mut engine = with_hand(1);
    engine
        .resolve_top_stack(&mut Decline)
        .expect("declining counters the spell");
    assert_eq!(engine.state.players[0].hand.len(), 1);
    assert!(engine.state.stack.is_empty());
}

/// Executes a triggered rule's effects in order with shared decisions.
fn resolve_rule_effects(
    engine: &mut GameEngine,
    rule: &Value,
    provider: &mut impl DecisionProvider,
) {
    admit(engine);
    let source = engine.state.players[0].battlefield[0].clone();
    let stack_object = StackObject {
        id: "stack:trigger".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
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
            provider,
        )
        .expect("the echo upkeep program resolves");
}

#[test]
fn echo_dash_cost_is_the_controllers_resolution_payment() {
    let rules = parsed_rules("Creature - Imp", "Echo—Discard a card.");
    let echo = &rules[0];
    assert_eq!(echo["condition"]["kind"], "sourceNeedsEcho");
    let setup = |card_in_hand: bool| {
        let mut engine = self::engine();
        engine.state.players[0].battlefield = vec![instance(
            "imp",
            "player-0",
            definition("imp", "Creature - Imp"),
        )];
        engine.state.players[0].hand = if card_in_hand {
            vec![instance(
                "spare",
                "player-0",
                definition("spare", "Sorcery"),
            )]
        } else {
            Vec::new()
        };
        engine
    };
    let imp_on_battlefield = |engine: &GameEngine| {
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "imp")
    };

    let mut engine = setup(true);
    resolve_rule_effects(&mut engine, echo, &mut Pay);
    assert!(imp_on_battlefield(&engine), "the echo cost was paid");
    assert!(engine.state.players[0].hand.is_empty(), "by discarding");

    let mut engine = setup(false);
    resolve_rule_effects(&mut engine, echo, &mut Pay);
    assert!(
        !imp_on_battlefield(&engine),
        "an empty hand cannot pay echo"
    );

    let mut engine = setup(true);
    resolve_rule_effects(&mut engine, echo, &mut Decline);
    assert!(!imp_on_battlefield(&engine), "declining sacrifices it");
    assert_eq!(engine.state.players[0].hand.len(), 1);
}

fn activations(engine: &mut GameEngine, source: &str) -> Vec<LegalAction> {
    admit(engine);
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some(source)
        })
        .collect()
}

fn activate(engine: &mut GameEngine, action: &LegalAction) {
    engine
        .apply_priority_action(action, &mut RandomAi::seeded(5))
        .expect("the activation pays its costs");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(5))
        .expect("the ability resolves");
}

fn counters(engine: &GameEngine, id: &str, kind: &str) -> i32 {
    engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == id)
        .and_then(|card| card.counters.get(kind).copied())
        .unwrap_or(0)
}

#[test]
fn another_counter_holder_excludes_the_source_from_the_distribution() {
    let text =
        "Remove a counter from another creature you control: Put a +1/+1 counter on this creature.";
    let mut source = definition("source", "Creature - Construct");
    source.rules = parsed_rules("Creature - Construct", text);
    let mut source = instance("source", "player-0", source);
    source.counters.insert("+1/+1".to_string(), 2);
    let mut engine = self::engine();
    engine.state.players[0].battlefield = vec![source];
    assert!(
        activations(&mut engine, "source").is_empty(),
        "the source's own counters cannot pay"
    );

    let mut holder = instance(
        "holder",
        "player-0",
        definition("holder", "Creature - Bird"),
    );
    holder.counters.insert("+1/+1".to_string(), 1);
    engine.state.players[0].battlefield.push(holder);
    let actions = activations(&mut engine, "source");
    assert_eq!(actions.len(), 1, "one counter on the other creature");
    activate(&mut engine, &actions[0]);
    assert_eq!(counters(&engine, "holder", "+1/+1"), 0);
    assert_eq!(counters(&engine, "source", "+1/+1"), 3);
}

#[test]
fn minus_x_loyalty_offers_each_x_up_to_the_loyalty_and_pays_it() {
    let mut walker = definition("source", "Legendary Planeswalker - Probe");
    walker.rules = parsed_rules("Legendary Planeswalker - Probe", "−X: You gain X life.");
    let mut walker = instance("source", "player-0", walker);
    walker.counters.insert("loyalty".to_string(), 3);
    let mut engine = self::engine();
    engine.state.players[0].battlefield = vec![walker];
    let actions = activations(&mut engine, "source");
    let announced = |action: &LegalAction| action.decisions.get("xValue").and_then(Value::as_i64);
    let mut offered = actions.iter().filter_map(announced).collect::<Vec<_>>();
    offered.sort_unstable();
    assert_eq!(offered, vec![0, 1, 2, 3], "X ranges over the loyalty");
    let two = actions
        .iter()
        .find(|action| announced(action) == Some(2))
        .expect("X = 2 is offered");
    activate(&mut engine, two);
    assert_eq!(counters(&engine, "source", "loyalty"), 1);
    assert_eq!(engine.state.players[0].life, 22);
}
