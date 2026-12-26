//! Keyword restatements over other zones, entry discards, departures of the
//! turn and the exile history, played from real Oracle text: the state each
//! card reads (a graveyard, the discarded cards, another creature, the
//! turn's events) decides exactly which counters and keywords appear.
use super::*;

const BLEEDING_EFFECT: &str = "At the beginning of combat on your turn, creatures you control gain flying until end of turn if a creature card in your graveyard has flying. The same is true for first strike, double strike, deathtouch, hexproof, indestructible, lifelink, menace, reach, trample, and vigilance.";
const FLANKER: &str = "Flash\nWhen this creature enters, choose one \u{2014}\n\u{2022} Put a +1/+1 counter on this creature for each creature that left the battlefield under your control this turn.\n\u{2022} You gain 2 life and scry 2.\n\u{2022} Exile target player's graveyard.";
const INDOMINUS: &str = "As Indominus Rex enters, discard any number of creature cards. It enters with a flying counter on it if a card discarded this way has flying. The same is true for first strike, double strike, deathtouch, hexproof, haste, indestructible, lifelink, menace, reach, trample, and vigilance.\nWhen Indominus Rex enters, draw a card for each counter on it.";
const ADAPTOID: &str = "Super-Adaptoid's power is equal to the number of legendary creatures you control.\nWhenever Super-Adaptoid enters or attacks, choose another target creature. If that creature has haste and Super-Adaptoid doesn't, put a haste counter on Super-Adaptoid. Do the same for flying, first strike, double strike, deathtouch, indestructible, lifelink, menace, reach, trample, and vigilance.";
const ENNIS: &str = "When Ennis enters, exile up to one other target creature you control. Return that card to the battlefield under its owner's control at the beginning of the next end step.\nAt the beginning of your end step, if one or more cards were put into exile this turn, put a +1/+1 counter on Ennis.";
const JUNJI: &str = "Flying, menace\nWhen Junji dies, choose one \u{2014}\n\u{2022} Each opponent discards two cards and loses 2 life.\n\u{2022} Put target non-Dragon creature card from a graveyard onto the battlefield under your control. You lose 2 life.";

const KEYWORDS: [&str; 12] = [
    "flying",
    "firstStrike",
    "doubleStrike",
    "deathtouch",
    "hexproof",
    "haste",
    "indestructible",
    "lifelink",
    "menace",
    "reach",
    "trample",
    "vigilance",
];

fn compiled(name: &str, type_line: &str, text: &str) -> CardDefinition {
    let mut definition = test_definition(name, type_line);
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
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
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .flat_map(|rule| {
            if value_kind(&rule) == Some("keywordExpansion") {
                rule["rules"].as_array().cloned().unwrap_or_default()
            } else {
                vec![rule]
            }
        })
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    definition
}

fn card(id: &str, type_line: &str, text: &str, owner: &str) -> CardInstance {
    test_instance(id, compiled(id, type_line, text), owner)
}

fn creature(id: &str, text: &str, owner: &str) -> CardInstance {
    card(id, "Creature \u{2014} Beast", text, owner)
}

/// Takes the option that mentions the most wanted words, else the first.
struct Prefer(Vec<&'static str>);

impl DecisionProvider for Prefer {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let score = |action: &LegalAction| {
            let text = serde_json::to_string(action).expect("an action serializes");
            self.0.iter().filter(|word| text.contains(**word)).count()
        };
        let best = request.options.iter().map(score).max().unwrap_or(0);
        request
            .options
            .iter()
            .position(|action| score(action) == best)
            .ok_or_else(|| EngineError::new("no option"))
    }
}

/// Player 0's turn, with empty hands and the given permanents of player 0.
fn game(battlefield: Vec<CardInstance>) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;
    for player in &mut engine.state.players {
        player.hand.clear();
    }
    engine.state.players[0].battlefield = battlefield;
    engine
}

fn settle(engine: &mut GameEngine, provider: &mut dyn DecisionProvider) {
    engine
        .commit_pending_triggered_targets(provider)
        .expect("trigger declarations are chosen");
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(provider)
            .expect("the stack object resolves");
        engine
            .commit_pending_triggered_targets(provider)
            .expect("trigger declarations are chosen");
    }
}

/// Resolves `card` as a permanent spell of player 0, then its triggers.
fn resolve_spell(engine: &mut GameEngine, card: CardInstance, provider: &mut dyn DecisionProvider) {
    engine.state.stack.push(StackObject {
        id: "stack:spell".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    settle(engine, provider);
}

fn permanent<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| &player.battlefield)
        .find(|card| card.instance_id == id)
        .unwrap_or_else(|| panic!("{id} is on the battlefield"))
}

fn keywords(engine: &GameEngine, id: &str) -> Vec<&'static str> {
    let permanent = permanent(engine, id);
    KEYWORDS
        .into_iter()
        .filter(|keyword| engine.permanent_has_effective_keyword(permanent, keyword))
        .collect()
}

fn counters(engine: &GameEngine, id: &str) -> BTreeMap<String, i32> {
    permanent(engine, id)
        .counters
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(name, count)| (name.clone(), *count))
        .collect()
}

fn size(engine: &GameEngine, permanent: &CardInstance) -> (i32, i32) {
    (
        engine.current_power(permanent),
        engine.current_toughness(permanent),
    )
}

fn count_of(entries: &[(&str, i32)]) -> BTreeMap<String, i32> {
    entries
        .iter()
        .map(|(name, count)| ((*name).to_string(), *count))
        .collect()
}

fn triggered_rule(card: &CardInstance, index: usize) -> Value {
    card.definition
        .rules
        .iter()
        .filter(|rule| value_kind(rule) == Some("triggeredAbility"))
        .nth(index)
        .cloned()
        .expect("a triggered ability")
}

/// Bleeding Effect: each keyword of a creature card in the controller's
/// graveyard is granted; a noncreature card's or another graveyard's is not.
#[test]
fn a_graveyard_creature_card_shares_each_of_its_keywords() {
    let mut engine = game(vec![
        card("bleeding", "Enchantment", BLEEDING_EFFECT, "player-0"),
        creature("bear", "", "player-0"),
    ]);
    engine.state.players[1].battlefield = vec![creature("theirs", "", "player-1")];
    engine.state.players[0].graveyard = vec![
        creature("flyer", "Flying, first strike", "player-0"),
        creature("giant", "Trample, haste", "player-0"),
        card(
            "vehicle",
            "Artifact \u{2014} Vehicle",
            "Lifelink",
            "player-0",
        ),
    ];
    engine.state.players[1].graveyard = vec![creature("other", "Menace", "player-1")];
    let source = engine.state.players[0].battlefield[0].clone();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(keywords(&engine, "bear").is_empty());
    engine.put_triggered_ability_on_stack(&source, triggered_rule(&source, 0));
    settle(&mut engine, &mut Prefer(vec![]));
    assert_eq!(
        keywords(&engine, "bear"),
        ["flying", "firstStrike", "trample"]
    );
    assert!(keywords(&engine, "theirs").is_empty());
}

/// Kutzil's Flanker, first mode: every creature that left under its
/// controller's control counts, wherever it went; nothing else does.
#[test]
fn the_flanker_counts_creatures_that_left_under_your_control() {
    let mut engine = game(vec![
        creature("dies", "", "player-0"),
        creature("bounced", "", "player-0"),
        creature("exiled", "", "player-0"),
        card("rock", "Artifact", "", "player-0"),
    ]);
    engine.state.players[1].battlefield = vec![creature("theirs", "", "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    for id in ["dies", "rock", "theirs"] {
        engine
            .move_permanent_to_graveyard_internal(id, "destroyed")
            .expect("the permanent dies");
    }
    engine
        .return_permanent_to_hand("bounced")
        .expect("the creature is returned");
    engine
        .exile_permanent("exiled")
        .expect("the creature is exiled");
    let flanker = creature("flanker", FLANKER, "player-0");
    resolve_spell(&mut engine, flanker, &mut Prefer(vec!["mode1"]));
    assert_eq!(counters(&engine, "flanker"), count_of(&[("+1/+1", 3)]));
}

#[test]
fn the_flanker_gains_life_or_exiles_a_graveyard_in_its_other_modes() {
    let mut engine = game(Vec::new());
    let flanker = creature("flanker", FLANKER, "player-0");
    resolve_spell(&mut engine, flanker.clone(), &mut Prefer(vec!["mode2"]));
    assert_eq!(engine.state.players[0].life, 22);
    assert!(counters(&engine, "flanker").is_empty());

    let mut engine = game(Vec::new());
    engine.state.players[0].graveyard = vec![creature("mine", "", "player-0")];
    engine.state.players[1].graveyard = vec![
        creature("theirs-a", "", "player-1"),
        creature("theirs-b", "", "player-1"),
    ];
    resolve_spell(&mut engine, flanker, &mut Prefer(vec!["mode3", "player-1"]));
    assert_eq!(engine.state.players[0].life, 20);
    assert_eq!(engine.state.players[0].graveyard.len(), 1);
    assert!(engine.state.players[1].graveyard.is_empty());
    assert_eq!(engine.state.players[1].exile.len(), 2);
}

/// Indominus Rex: the discarded cards decide the counters, the counters
/// grant their keywords, and the enters ability draws one card for each.
#[test]
fn an_entry_discard_gives_the_keyword_counters_of_the_discarded_cards() {
    let mut engine = game(Vec::new());
    engine.state.players[0].hand = vec![
        creature("flyer", "Flying, first strike", "player-0"),
        creature("double", "Double strike, flying", "player-0"),
        card("sorcery", "Sorcery", "", "player-0"),
    ];
    let library = engine.state.players[0].library.len();
    let rex = card(
        "Indominus Rex, Alpha",
        "Legendary Creature \u{2014} Dinosaur Mutant",
        INDOMINUS,
        "player-0",
    );
    // The first option discards every offered card.
    resolve_spell(&mut engine, rex, &mut Prefer(vec![]));
    let rex = "Indominus Rex, Alpha";
    assert_eq!(
        counters(&engine, rex),
        count_of(&[("double strike", 1), ("first strike", 1), ("flying", 1)])
    );
    assert_eq!(
        keywords(&engine, rex),
        ["flying", "firstStrike", "doubleStrike"]
    );
    let player = &engine.state.players[0];
    assert_eq!(player.graveyard.len(), 2);
    assert_eq!(player.library.len(), library - 3);
    assert_eq!(player.hand.len(), 4);
    assert!(player.hand.iter().any(|card| card.instance_id == "sorcery"));
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "cardDiscarded")
            .count(),
        2
    );
}

/// Discarding nothing is legal: no counter, no card drawn. Several
/// discarded cards are one `one or more cards` event.
#[test]
fn an_entry_discard_may_be_empty_and_is_one_event() {
    struct DiscardNothing;
    impl DecisionProvider for DiscardNothing {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Ok(request.options.len() - 1)
        }
    }
    let rex = || {
        card(
            "Indominus Rex, Alpha",
            "Legendary Creature \u{2014} Dinosaur Mutant",
            INDOMINUS,
            "player-0",
        )
    };
    let hand = || {
        vec![
            creature("flyer", "Flying", "player-0"),
            creature("runner", "Haste", "player-0"),
        ]
    };
    let mut engine = game(Vec::new());
    engine.state.players[0].hand = hand();
    resolve_spell(&mut engine, rex(), &mut DiscardNothing);
    assert!(counters(&engine, "Indominus Rex, Alpha").is_empty());
    assert_eq!(engine.state.players[0].hand.len(), 2);
    assert!(engine.state.players[0].graveyard.is_empty());

    let mut engine = game(vec![card(
        "observer",
        "Enchantment",
        "Whenever you discard one or more cards, you gain 1 life.",
        "player-0",
    )]);
    engine.state.players[0].hand = hand();
    resolve_spell(&mut engine, rex(), &mut Prefer(vec![]));
    assert_eq!(engine.state.players[0].graveyard.len(), 2);
    assert_eq!(engine.state.players[0].life, 21);
}

/// Super-Adaptoid: a counter for each keyword the target has and it lacks;
/// repeating the ability on the same creature adds nothing.
#[test]
fn the_adaptoid_copies_only_the_keywords_it_lacks() {
    let mut engine = game(vec![creature(
        "model",
        "Haste, flying, double strike, hexproof",
        "player-0",
    )]);
    let adaptoid = card(
        "Super-Adaptoid",
        "Legendary Artifact Creature \u{2014} Robot Villain",
        ADAPTOID,
        "player-0",
    );
    let trigger = triggered_rule(&adaptoid, 0);
    assert_eq!(value_kind(&trigger["event"]), Some("oneOf"), "{trigger:#}");
    let mut provider = Prefer(vec!["model"]);
    resolve_spell(&mut engine, adaptoid, &mut provider);
    let expected = count_of(&[("double strike", 1), ("flying", 1), ("haste", 1)]);
    assert_eq!(counters(&engine, "Super-Adaptoid"), expected);
    // Hexproof is not one of its listed keywords.
    assert_eq!(
        keywords(&engine, "Super-Adaptoid"),
        ["flying", "doubleStrike", "haste"]
    );
    let source = permanent(&engine, "Super-Adaptoid").clone();
    engine.put_triggered_ability_on_stack(&source, trigger);
    settle(&mut engine, &mut provider);
    assert_eq!(counters(&engine, "Super-Adaptoid"), expected);
}

fn ennis() -> CardInstance {
    card(
        "Ennis, Debate Moderator",
        "Legendary Creature \u{2014} Human Cleric",
        ENNIS,
        "player-0",
    )
}

/// Ennis: the exile this turn is remembered although the card came back.
#[test]
fn ennis_grows_when_a_card_was_exiled_this_turn_even_if_it_returned() {
    let mut engine = game(vec![creature("friend", "", "player-0")]);
    let mut provider = Prefer(vec!["friend"]);
    resolve_spell(&mut engine, ennis(), &mut provider);
    assert_eq!(engine.state.players[0].exile.len(), 1);
    engine.state.step = GameStep::EndStep;
    engine.enqueue_step_triggers("endStep");
    settle(&mut engine, &mut provider);
    permanent(&engine, "friend");
    assert_eq!(
        counters(&engine, "Ennis, Debate Moderator"),
        count_of(&[("+1/+1", 1)])
    );
}

/// Exiling a token puts no card into exile (CR 111.7); a card from a hidden
/// zone, whoever owns it, counts.
#[test]
fn only_cards_count_as_put_into_exile() {
    let mut token = compiled("token", "Creature \u{2014} Beast", "");
    token.is_token = true;
    let token = test_instance("token", token, "player-0");
    let mut engine = game(vec![ennis(), token]);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .exile_permanent("token")
        .expect("the token is exiled");
    engine.enqueue_step_triggers("endStep");
    assert!(engine.state.stack.is_empty());

    let mut engine = game(vec![ennis()]);
    engine.state.players[1].graveyard = vec![creature("theirs", "", "player-1")];
    let flanker = creature("flanker", FLANKER, "player-0");
    resolve_spell(&mut engine, flanker, &mut Prefer(vec!["mode3", "player-1"]));
    engine.enqueue_step_triggers("endStep");
    settle(&mut engine, &mut Prefer(vec![]));
    assert_eq!(
        counters(&engine, "Ennis, Debate Moderator"),
        count_of(&[("+1/+1", 1)])
    );
}

/// Anointed Procession doubles the two Cat tokens of Regal Caracal, whose
/// static ability applies to every one of them and not to itself.
#[test]
fn a_token_doubler_doubles_the_cats_of_an_enters_ability() {
    let mut engine = game(vec![card(
        "procession",
        "Enchantment",
        "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.",
        "player-0",
    )]);
    let caracal = card(
        "caracal",
        "Creature \u{2014} Cat",
        "Other Cats you control get +1/+1 and have lifelink. (Damage dealt by those creatures also causes you to gain that much life.)\nWhen this creature enters, create two 1/1 white Cat creature tokens with lifelink.",
        "player-0",
    );
    resolve_spell(&mut engine, caracal, &mut Prefer(vec![]));
    let tokens = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.is_token)
        .collect::<Vec<_>>();
    assert_eq!(tokens.len(), 4);
    for token in tokens {
        assert_eq!(size(&engine, token), (2, 2));
        assert!(engine.permanent_has_effective_keyword(token, "lifelink"));
    }
    let caracal = permanent(&engine, "caracal");
    assert_eq!(size(&engine, caracal), (2, 2));
}

/// Ocelot Pride copies each token that entered this turn, whatever it is and
/// however many Cats its first instruction created: with a token doubler it
/// creates two Cats, then two copies of each token of the turn.
#[test]
fn each_token_that_entered_this_turn_is_copied_as_itself() {
    let lands = |count: usize| {
        (0..count).map(|index| {
            card(
                &format!("land-{index}"),
                "Land",
                "{T}: Add {C}.",
                "player-0",
            )
        })
    };
    let ocelot = || {
        card(
            "ocelot",
            "Creature \u{2014} Cat",
            "First strike, lifelink\nAscend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nAt the beginning of your end step, if you gained life this turn, create a 1/1 white Cat creature token. Then if you have the city's blessing, for each token you control that entered this turn, create a token that's a copy of it.",
            "player-0",
        )
    };
    let doubler = || {
        card(
            "procession",
            "Enchantment",
            "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.",
            "player-0",
        )
    };
    // (doubled, lands, Dogs, Cats): one Dog enters first, two when doubled.
    for (doubled, land_count, dogs, cats) in [
        (false, 9, 2, 2),
        (true, 9, 6, 6),
        (false, 2, 1, 1),
        (true, 2, 2, 2),
    ] {
        let mut old = compiled("Old Token", "Creature \u{2014} Beast", "");
        old.is_token = true;
        let mut battlefield = vec![ocelot(), test_instance("old", old, "player-0")];
        battlefield.extend(lands(land_count));
        if doubled {
            battlefield.push(doubler());
        }
        let mut engine = game(battlefield);
        let mut provider = Prefer(vec![]);
        let arrival = creature(
            "arrival",
            "When this creature enters, you gain 1 life and create a 2/2 green Dog creature token.",
            "player-0",
        );
        resolve_spell(&mut engine, arrival, &mut provider);
        engine.state.step = GameStep::EndStep;
        engine.enqueue_step_triggers("endStep");
        settle(&mut engine, &mut provider);
        let tokens = |subtype: &str| {
            engine.state.players[0]
                .battlefield
                .iter()
                .filter(|card| card.definition.is_token)
                .filter(|card| card.definition.type_line.contains(subtype))
                .count()
        };
        assert_eq!(
            (tokens("Dog"), tokens("Cat"), tokens("Beast")),
            (dogs, cats, 1),
            "doubled {doubled}, {land_count} lands"
        );
    }
}

/// Kaya's Ghostform returns the enchanted creature whether it died or was
/// exiled, under the Aura's controller.
#[test]
fn an_aura_returns_the_creature_that_died_or_was_exiled() {
    for exiled in [false, true] {
        let mut aura = card(
            "ghostform",
            "Enchantment \u{2014} Aura",
            "Enchant creature or planeswalker you control\nWhen enchanted permanent dies or is put into exile, return that card to the battlefield under your control.",
            "player-0",
        );
        aura.attached_to = Some("bear".to_string());
        let mut engine = game(vec![creature("bear", "", "player-0"), aura]);
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        if exiled {
            engine.exile_permanent("bear").expect("the bear is exiled");
        } else {
            engine
                .move_permanent_to_graveyard_internal("bear", "destroyed")
                .expect("the bear dies");
        }
        assert!(engine.permanent_position("bear").is_none());
        settle(&mut engine, &mut Prefer(vec![]));
        assert_eq!(permanent(&engine, "bear").controller, "player-0");
        assert!(engine.state.players[0].exile.is_empty());
    }
}

/// Junji's second mode takes a non-Dragon creature card from any graveyard.
#[test]
fn junji_reanimates_a_non_dragon_from_an_opposing_graveyard() {
    let mut engine = game(vec![card(
        "Junji, the Midnight Sky",
        "Legendary Creature \u{2014} Dragon Spirit",
        JUNJI,
        "player-0",
    )]);
    engine.state.players[1].graveyard = vec![
        card("wyrm", "Creature \u{2014} Dragon", "", "player-1"),
        creature("titan", "", "player-1"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard_internal("Junji, the Midnight Sky", "destroyed")
        .expect("Junji dies");
    settle(&mut engine, &mut Prefer(vec!["mode2", "wyrm"]));
    assert_eq!(permanent(&engine, "titan").controller, "player-0");
    assert_eq!(engine.state.players[1].graveyard.len(), 1);
    assert_eq!(engine.state.players[0].life, 18);
    assert_eq!(engine.state.players[1].life, 20);
}

/// Demolisher Spawn pumps the other attackers only.
#[test]
fn an_attack_bonus_for_others_skips_its_source_and_nonattackers() {
    let spawn = card(
        "spawn",
        "Enchantment Creature \u{2014} Horror",
        "Trample, haste\nDelirium \u{2014} Whenever this creature attacks, if there are four or more card types among cards in your graveyard, other attacking creatures get +4/+4 until end of turn.",
        "player-0",
    );
    let mut engine = game(vec![
        spawn,
        creature("partner", "", "player-0"),
        creature("home", "", "player-0"),
    ]);
    for attacker in &mut engine.state.players[0].battlefield[..2] {
        attacker.flags.insert("attacking".to_string(), true);
    }
    engine.state.players[0].graveyard = ["Artifact", "Instant", "Sorcery", "Creature"]
        .into_iter()
        .map(|kind| card(kind, kind, "", "player-0"))
        .collect();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    for id in ["spawn", "partner"] {
        engine.state.combat.attackers.push(DeclaredAttacker {
            attacker_id: id.to_string(),
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        });
    }
    let source = permanent(&engine, "spawn").clone();
    engine.put_triggered_ability_on_stack(&source, triggered_rule(&source, 0));
    settle(&mut engine, &mut Prefer(vec![]));
    let sizes = ["spawn", "partner", "home"].map(|id| size(&engine, permanent(&engine, id)));
    assert_eq!(sizes, [(2, 2), (6, 6), (2, 2)]);
}
