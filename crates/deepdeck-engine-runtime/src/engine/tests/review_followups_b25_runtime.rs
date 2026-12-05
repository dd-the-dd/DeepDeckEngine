//! Batch 24/25 review follow-ups: runtime proofs of compiled real Oracle text
//! (Oracle text -> primitive IR -> engine behavior) for readings the parser
//! fixtures only pin structurally: a performer's own choices, a count that
//! reads hybrid and Phyrexian symbols once each, a trigger's `If you don't`
//! branch, per-member resolution-time values, and bounced-permanent LKI.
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
    assert_eq!(parsed.status, "canonical", "{name}: {oracle}");
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{name}: {rule:#}"))
        .collect()
}

/// A scripted provider: card selections by decision id, `may` decisions
/// accepted or declined, casts by card id; it records who was asked.
#[derive(Default)]
struct Script {
    picks: BTreeMap<&'static str, Vec<&'static str>>,
    accept_optional: bool,
    cast: Option<&'static str>,
    asked: Vec<(String, String)>,
}

impl Script {
    fn accepting() -> Self {
        Self {
            accept_optional: true,
            ..Self::default()
        }
    }

    fn pick(mut self, decision: &'static str, ids: &[&'static str]) -> Self {
        self.picks.insert(decision, ids.to_vec());
        self
    }

    fn asked_of(&self, decision: &str) -> Vec<&str> {
        self.asked
            .iter()
            .filter(|(id, _)| id == decision)
            .map(|(_, player)| player.as_str())
            .collect()
    }
}

fn declines(action: &LegalAction) -> bool {
    action.label.contains("Decline")
        || action
            .decisions
            .values()
            .any(|value| *value == json!(["Decline"]) || *value == json!(false))
}

impl DecisionProvider for Script {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if let Some(wanted) = self.cast
            && let Some(index) = request.options.iter().position(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some(wanted)
            })
        {
            return Ok(index);
        }
        if request.kind == DecisionKind::ResolutionChoice && request.options.iter().any(declines) {
            self.asked
                .push(("optional".to_string(), request.player_id.clone()));
            let wanted = |action: &LegalAction| declines(action) != self.accept_optional;
            return request
                .options
                .iter()
                .position(wanted)
                .ok_or_else(|| EngineError::new("the optional decision has no such option"));
        }
        EmeritusDecisionProvider.choose(state, request)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let Some(DecisionChoice::CardSelection {
            decision_id,
            candidate_card_instance_ids,
            minimum,
            ..
        }) = request.choice.as_ref()
        else {
            let index = self.choose(state, request)?;
            return Ok(request.options[index]
                .decisions
                .values()
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect());
        };
        self.asked
            .push((decision_id.clone(), request.player_id.clone()));
        Ok(match self.picks.get(decision_id.as_str()) {
            Some(ids) => ids.iter().map(|id| id.to_string()).collect(),
            None => candidate_card_instance_ids
                .iter()
                .take(*minimum)
                .cloned()
                .collect(),
        })
    }
}

fn permanent(id: &str, type_line: &str, cost: &str, owner: &str, controller: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = cost.to_string();
    let mut card = test_instance(id, definition, owner);
    card.controller = controller.to_string();
    card
}

fn stack_for(
    source: &CardInstance,
    kind: &str,
    rule: &Value,
    targets: BTreeMap<String, TargetRef>,
    decisions: BTreeMap<String, Value>,
) -> StackObject {
    StackObject {
        id: format!("stack:{}", source.instance_id),
        controller: source.controller.clone(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(kind.to_string()),
        ability_rule: Some(rule.clone()),
        decisions,
        targets,
    }
}

fn run<P: DecisionProvider>(engine: &mut GameEngine, stack: &StackObject, provider: &mut P) {
    let effects = stack.ability_rule.as_ref().expect("a rule")["effects"].clone();
    execute_effects_at_resolution_start(
        engine,
        &effects,
        stack,
        &mut BTreeMap::new(),
        &mut stack.decisions.clone(),
        provider,
    )
    .expect("the compiled program executes");
}

fn has(cards: &[CardInstance], id: &str) -> bool {
    cards.iter().any(|card| card.instance_id == id)
}

fn shuffled_players(engine: &GameEngine, events_before: usize) -> Vec<Option<String>> {
    engine.state.events[events_before..]
        .iter()
        .filter(|event| event.kind == "zoneShuffled")
        .map(|event| event.player_id.clone())
        .collect()
}

fn rule_with<'a>(rules: &'a [Value], key: &str) -> &'a Value {
    rules
        .iter()
        .find(|rule| rule.get(key).is_some())
        .unwrap_or_else(|| panic!("a rule with {key}: {rules:#?}"))
}

/// Teferi, Temporal Pilgrim -12: `Target opponent chooses a permanent they
/// control and returns it to its owner's hand. Then they shuffle each
/// nonland permanent they control into its owner's library.` The target
/// opponent makes the choice and acts; only permanents that opponent
/// controls move (lands stay, the controller's own permanents stay), each
/// goes to its own owner's library, and only a library that received a card
/// is shuffled.
#[test]
fn teferi_minus_twelve_moves_only_the_target_opponents_nonland_permanents() {
    let rules = parsed_rules(
        "Teferi, Temporal Pilgrim",
        "Legendary Planeswalker \u{2014} Teferi",
        "{3}{U}{U}",
        "\u{2212}12: Target opponent chooses a permanent they control and returns it to its owner's hand. Then they shuffle each nonland permanent they control into its owner's library.",
    );
    let rule = rule_with(&rules, "effects");
    let mut engine = test_engine(2);
    let teferi = permanent(
        "teferi",
        "Legendary Planeswalker - Teferi",
        "{3}{U}{U}",
        "player-0",
        "player-0",
    );
    engine.state.players[0].battlefield = vec![
        teferi.clone(),
        permanent("mine", "Artifact", "{2}", "player-0", "player-0"),
    ];
    engine.state.players[1].battlefield = vec![
        permanent(
            "their-land",
            "Basic Land - Forest",
            "",
            "player-1",
            "player-1",
        ),
        permanent("their-relic", "Artifact", "{1}", "player-1", "player-1"),
        permanent("their-creature", "Creature", "{2}", "player-1", "player-1"),
        // Controlled by the target opponent, owned by the ability's controller.
        permanent("borrowed", "Artifact", "{3}", "player-0", "player-1"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let (hand_0, hand_1) = (
        engine.state.players[0].hand.len(),
        engine.state.players[1].hand.len(),
    );
    let (library_0, library_1) = (
        engine.state.players[0].library.len(),
        engine.state.players[1].library.len(),
    );
    let target_id = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("one declared player")
        .to_string();
    let targets = BTreeMap::from([(
        target_id,
        TargetRef::Player {
            player_id: "player-1".to_string(),
        },
    )]);
    let stack = stack_for(&teferi, "activatedAbility", rule, targets, BTreeMap::new());
    let mut script = Script::accepting().pick("effect0:choosePermanents", &["their-relic"]);
    let events_before = engine.state.events.len();
    run(&mut engine, &stack, &mut script);

    // The target opponent made the choice.
    assert_eq!(script.asked_of("effect0:choosePermanents"), ["player-1"]);
    // The chosen permanent returned to its owner's hand; the shuffle then
    // took the opponent's other nonland permanents to their owners' libraries.
    assert!(has(&engine.state.players[1].hand, "their-relic"));
    assert_eq!(engine.state.players[1].hand.len(), hand_1 + 1);
    assert_eq!(engine.state.players[0].hand.len(), hand_0);
    assert!(has(&engine.state.players[1].library, "their-creature"));
    assert!(has(&engine.state.players[0].library, "borrowed"));
    assert_eq!(engine.state.players[1].library.len(), library_1 + 1);
    assert_eq!(engine.state.players[0].library.len(), library_0 + 1);
    // The land stays, and so do the ability controller's own permanents.
    let remaining = |player: usize| {
        engine.state.players[player]
            .battlefield
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(remaining(1), ["their-land"]);
    assert_eq!(remaining(0), ["teferi", "mine"]);
    // Each library that received a card is shuffled once, no other.
    let mut shuffled = shuffled_players(&engine, events_before);
    shuffled.sort();
    assert_eq!(
        shuffled,
        vec![Some("player-0".to_string()), Some("player-1".to_string())]
    );
}

/// Springjack Shepherd: `create a 0/1 white Goat creature token for each
/// white mana symbol in the mana costs of permanents you control.` Hybrid,
/// Phyrexian and twobrid symbols that include white count once each; other
/// colors and the opponent's permanents do not.
#[test]
fn springjack_shepherd_counts_each_white_symbol_once_including_hybrid_and_phyrexian() {
    let rules = parsed_rules(
        "Springjack Shepherd",
        "Creature \u{2014} Kithkin Wizard",
        "{3}{W}",
        "Chroma \u{2014} When this creature enters, create a 0/1 white Goat creature token for each white mana symbol in the mana costs of permanents you control.",
    );
    let rule = rule_with(&rules, "effects");
    let mut engine = test_engine(2);
    let shepherd = permanent("shepherd", "Creature", "{3}{W}", "player-0", "player-0");
    engine.state.players[0].battlefield = vec![
        shepherd.clone(),
        // Two plain symbols.
        permanent("plain", "Artifact", "{W}{W}", "player-0", "player-0"),
        // One hybrid and one Phyrexian white symbol.
        permanent(
            "hybrid-phyrexian",
            "Artifact",
            "{W/U}{W/P}",
            "player-0",
            "player-0",
        ),
        // A twobrid symbol that includes white.
        permanent("twobrid", "Artifact", "{2/W}", "player-0", "player-0"),
        // Hybrid and plain symbols of other colors, and a symbol-free cost.
        permanent(
            "other",
            "Artifact",
            "{R}{G/U}{B/P}{4}",
            "player-0",
            "player-0",
        ),
    ];
    engine.state.players[1].battlefield = vec![permanent(
        "theirs",
        "Artifact",
        "{W}{W}{W}",
        "player-1",
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack = stack_for(
        &shepherd,
        "triggeredAbility",
        rule,
        BTreeMap::new(),
        BTreeMap::new(),
    );
    run(&mut engine, &stack, &mut Script::accepting());
    let goats = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.type_line.contains("Goat"))
        .count();
    // The Shepherd's own {W} plus 2 + 2 + 1.
    assert_eq!(goats, 6);
    assert!(
        engine.state.players[1]
            .battlefield
            .iter()
            .all(|card| !card.definition.type_line.contains("Goat"))
    );
}

/// Kellan, the Kid: `you may cast a permanent spell with equal or lesser
/// mana value from your hand without paying its mana cost. If you don't,
/// you may put a land card from your hand onto the battlefield.` The land
/// branch is the decline of the cast: it is offered only when no spell was
/// cast, and a permanent spell of greater mana value or a nonpermanent
/// spell is never a candidate.
#[test]
fn kellans_if_you_dont_branch_puts_a_land_only_when_no_spell_was_cast() {
    let rules = parsed_rules(
        "Kellan, the Kid",
        "Legendary Creature \u{2014} Human Rogue",
        "{1}{G}{W}",
        "Whenever you cast a spell from anywhere other than your hand, you may cast a permanent spell with equal or lesser mana value from your hand without paying its mana cost. If you don't, you may put a land card from your hand onto the battlefield.",
    );
    let rule = rule_with(&rules, "effects");
    let setup = || {
        let mut engine = test_engine(2);
        engine.state.active_player = 0;
        engine.state.priority_player = Some(0);
        engine.state.step = GameStep::PrecombatMain;
        let kellan = permanent(
            "kellan",
            "Legendary Creature - Human Rogue",
            "{1}{G}{W}",
            "player-0",
            "player-0",
        );
        engine.state.players[0].battlefield = vec![kellan.clone()];
        engine.state.players[0].hand = vec![
            permanent("small", "Creature", "{1}{G}", "player-0", "player-0"),
            permanent("large", "Creature", "{4}{G}", "player-0", "player-0"),
            permanent("instant", "Instant", "{G}", "player-0", "player-0"),
            permanent("forest", "Basic Land - Forest", "", "player-0", "player-0"),
        ];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let decisions = BTreeMap::from([("triggeringSpellManaValue".to_string(), json!(3))]);
        let stack = stack_for(
            &kellan,
            "triggeredAbility",
            rule,
            BTreeMap::new(),
            decisions,
        );
        (engine, stack)
    };
    let on_stack = |engine: &GameEngine, id: &str| {
        engine
            .state
            .stack
            .iter()
            .any(|object| object.card.instance_id == id)
    };

    // The cast is accepted: the permanent spell of equal or lesser mana
    // value is cast, and no land is offered or put onto the battlefield.
    let (mut engine, stack) = setup();
    let mut script = Script::accepting().pick("optionalCardDeployment", &["forest"]);
    script.cast = Some("small");
    run(&mut engine, &stack, &mut script);
    assert!(on_stack(&engine, "small"), "the permanent spell was cast");
    assert!(script.asked_of("optionalCardDeployment").is_empty());
    assert!(has(&engine.state.players[0].hand, "forest"));
    assert!(!has(&engine.state.players[0].battlefield, "forest"));
    assert!(has(&engine.state.players[0].hand, "large"));
    assert!(has(&engine.state.players[0].hand, "instant"));

    // The cast is declined: the land branch is offered, and the land chosen
    // enters the battlefield; the other hand cards stay.
    let (mut engine, stack) = setup();
    let mut script = Script::default().pick("optionalCardDeployment", &["forest"]);
    run(&mut engine, &stack, &mut script);
    assert!(engine.state.stack.is_empty(), "no spell was cast");
    assert_eq!(script.asked_of("optionalCardDeployment"), ["player-0"]);
    assert!(has(&engine.state.players[0].battlefield, "forest"));
    assert!(has(&engine.state.players[0].hand, "small"));

    // Both options declined: nothing happens.
    let (mut engine, stack) = setup();
    let mut script = Script::default().pick("optionalCardDeployment", &[]);
    run(&mut engine, &stack, &mut script);
    assert!(engine.state.stack.is_empty());
    assert!(has(&engine.state.players[0].hand, "forest"));
    assert!(!has(&engine.state.players[0].battlefield, "forest"));
}

/// Double Trouble: `Double the power of each creature you control until
/// end of turn.` Each creature gets its own resolution-time power as the
/// bonus: the members are independent, the opponent's creature is
/// unaffected, and the bonus is fixed when the spell resolves.
#[test]
fn doubling_each_creatures_power_uses_that_creatures_own_resolution_time_power() {
    let rules = parsed_rules(
        "Double Trouble",
        "Sorcery",
        "{1}{R}",
        "Double the power of each creature you control until end of turn.",
    );
    let rule = rule_with(&rules, "effects");
    let creature = |id: &str, power: &str, owner: &str| {
        let mut card = permanent(id, "Creature", "{1}", owner, owner);
        card.definition.power = Some(power.to_string());
        card.definition.toughness = Some("4".to_string());
        card
    };
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        creature("two", "2", "player-0"),
        creature("three", "3", "player-0"),
        creature("zero", "0", "player-0"),
    ];
    engine.state.players[1].battlefield = vec![creature("theirs", "5", "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let spell = permanent(
        "double-trouble",
        "Sorcery",
        "{1}{R}",
        "player-0",
        "player-0",
    );
    let stack = stack_for(
        &spell,
        "spellAbility",
        rule,
        BTreeMap::new(),
        BTreeMap::new(),
    );
    run(&mut engine, &stack, &mut Script::accepting());
    let power = |engine: &GameEngine, player: usize, id: &str| {
        let card = engine.state.players[player]
            .battlefield
            .iter()
            .find(|card| card.instance_id == id)
            .expect("the creature is on the battlefield");
        engine.current_power(card)
    };
    assert_eq!(power(&engine, 0, "two"), 4);
    assert_eq!(power(&engine, 0, "three"), 6);
    assert_eq!(power(&engine, 0, "zero"), 0);
    assert_eq!(power(&engine, 1, "theirs"), 5, "not a creature you control");
    // The bonus was fixed at resolution: a later change does not redouble it.
    engine.state.players[0].battlefield[0].power_modifier += 1;
    assert_eq!(power(&engine, 0, "two"), 5);
    assert_eq!(power(&engine, 0, "three"), 6);
}

/// Chain of Vapor: `Return target nonland permanent to its owner's hand.
/// Then that permanent's controller may sacrifice a land of their choice.
/// If the player does, they may copy this spell and may choose a new target
/// for that copy.` The permanent's controller (last known after it left, not
/// its owner or the caster) decides, sacrifices and controls the copy
/// (CR 608.2h, 707.10); a declined sacrifice has no copy.
#[test]
fn chain_of_vapor_gives_the_bounced_permanents_controller_the_sacrifice_and_the_copy() {
    let rules = parsed_rules(
        "Chain of Vapor",
        "Instant",
        "{U}",
        "Return target nonland permanent to its owner's hand. Then that permanent's controller may sacrifice a land of their choice. If the player does, they may copy this spell and may choose a new target for that copy.",
    );
    let setup = || {
        let mut engine = test_engine(2);
        engine.state.active_player = 0;
        engine.state.priority_player = Some(0);
        engine.state.step = GameStep::PrecombatMain;
        let mut chain = test_definition("chain", "Instant");
        chain.mana_cost = "{U}".to_string();
        chain.rules = rules.clone();
        engine.state.players[0].hand = vec![test_instance("chain", chain, "player-0")];
        engine.state.players[0].battlefield = vec![
            mana_source("island", "Basic Land - Island", "{U}", None),
            permanent("my-land", "Basic Land - Forest", "", "player-0", "player-0"),
        ];
        engine.state.players[1].battlefield = vec![
            // Owned by the caster, controlled by the opponent.
            permanent("stolen", "Artifact", "{3}", "player-0", "player-1"),
            permanent(
                "their-land",
                "Basic Land - Swamp",
                "",
                "player-1",
                "player-1",
            ),
        ];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        engine
    };
    let cast = |engine: &mut GameEngine, script: &mut Script| {
        let action = engine
            .legal_priority_actions(0)
            .into_iter()
            .find(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some("chain")
                    && action.targets.values().any(|target| {
                        matches!(target, TargetRef::Permanent { instance_id } if instance_id == "stolen")
                    })
            })
            .expect("Chain of Vapor can target the stolen artifact");
        engine
            .apply_priority_action(&action, script)
            .expect("Chain of Vapor is cast");
        engine
            .resolve_top_stack(script)
            .expect("Chain of Vapor resolves");
    };

    // Accepted: the opponent (the permanent's controller) sacrifices their
    // own land and controls the copy; the artifact returned to its owner.
    let mut engine = setup();
    let mut script = Script::accepting();
    cast(&mut engine, &mut script);
    assert!(has(&engine.state.players[0].hand, "stolen"), "owner's hand");
    assert!(has(&engine.state.players[1].graveyard, "their-land"));
    assert!(has(&engine.state.players[0].battlefield, "my-land"));
    assert!(
        script
            .asked_of("optional")
            .iter()
            .all(|player| *player == "player-1"),
        "{:?}",
        script.asked
    );
    assert!(
        engine
            .state
            .stack
            .iter()
            .any(|object| object.controller == "player-1"),
        "the sacrificing player controls the copy"
    );

    // Declined: no land is sacrificed and no copy is made.
    let mut engine = setup();
    cast(&mut engine, &mut Script::default());
    assert!(has(&engine.state.players[0].hand, "stolen"));
    assert!(has(&engine.state.players[1].battlefield, "their-land"));
    assert!(engine.state.players[1].graveyard.is_empty());
    assert!(engine.state.stack.is_empty());
}

/// Elemental Teachings: `Search your library for up to four land cards with
/// different names and reveal them. An opponent chooses two of those cards.
/// Put the chosen cards into your graveyard and the rest onto the
/// battlefield tapped, then shuffle.` The opponent makes the split.
#[test]
fn elemental_teachings_lets_an_opponent_split_the_found_lands() {
    let rules = parsed_rules(
        "Elemental Teachings",
        "Sorcery",
        "{X}",
        "Search your library for up to four land cards with different names and reveal them. An opponent chooses two of those cards. Put the chosen cards into your graveyard and the rest onto the battlefield tapped, then shuffle.",
    );
    let rule = rule_with(&rules, "effects");
    let mut engine = test_engine(2);
    let lands = ["land-a", "land-b", "land-c", "land-d", "land-e"];
    engine.state.players[0].library = lands
        .iter()
        .map(|id| permanent(id, "Basic Land - Forest", "", "player-0", "player-0"))
        .collect();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let spell = permanent("teachings", "Sorcery", "{X}", "player-0", "player-0");
    let stack = stack_for(
        &spell,
        "spellAbility",
        rule,
        BTreeMap::new(),
        BTreeMap::new(),
    );
    let mut script = Script::accepting()
        .pick("searchedCards", &["land-a", "land-b", "land-c", "land-d"])
        .pick("cardsForHand", &["land-a", "land-b"]);
    run(&mut engine, &stack, &mut script);
    assert_eq!(script.asked_of("searchedCards"), ["player-0"]);
    assert_eq!(script.asked_of("cardsForHand"), ["player-1"]);
    let graveyard = &engine.state.players[0].graveyard;
    assert!(has(graveyard, "land-a") && has(graveyard, "land-b"));
    let battlefield = &engine.state.players[0].battlefield;
    for id in ["land-c", "land-d"] {
        let land = battlefield
            .iter()
            .find(|card| card.instance_id == id)
            .unwrap_or_else(|| panic!("{id} enters the battlefield"));
        assert!(land.tapped, "{id} enters tapped");
    }
    assert!(has(&engine.state.players[0].library, "land-e"));
    assert_eq!(engine.state.players[0].library.len(), 1);
}
