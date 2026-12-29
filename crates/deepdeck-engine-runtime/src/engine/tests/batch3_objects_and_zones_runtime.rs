//! Real Oracle text -> primitive IR -> engine behavior of batch 3's object
//! moves: a spell put on its owner's library or left alone when no target is
//! chosen (CR 115.6, 401.7), the source and a target shuffled into their
//! owners' libraries (CR 701.24b), and the cards exiled with a permanent put
//! onto the battlefield when it dies (CR 607.2a, 603.10a).
use super::*;

const WHALE: &str = "When this creature enters, choose up to one target creature spell or planeswalker spell. Its owner puts it on their choice of the top or bottom of their library.";
const SWIMMER: &str = "{1}{U}, {T}: Shuffle this creature and target creature with a stun counter on it into their owners' libraries.";
const KEEPER: &str = "Landfall \u{2014} Whenever a land you control enters, exile target permanent card with mana value 3 or less from your graveyard.\nWhen this creature dies, put each permanent card exiled with it onto the battlefield under the control of that card's owner.";

fn permanent(id: &str, oracle: &str) -> CardInstance {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Quiet Beast".to_string(),
        type_line: "Creature \u{2014} Beast".to_string(),
        mana_cost: Some("{1}{U}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.diagnostics);
    let mut definition = test_definition(id, "Creature - Beast");
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    let mut instance = test_instance(id, definition, "player-0");
    instance.summoning_sick = false;
    instance
}

fn creature(id: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Creature - Bear"), owner)
}

fn holds(cards: &[CardInstance], id: &str) -> bool {
    cards.iter().any(|card| card.instance_id == id)
}

/// Declares a target or none as told, and takes the first or the last option
/// of every other choice.
struct Chooses {
    target: bool,
    last: bool,
}

impl DecisionProvider for Chooses {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let targeting = request
            .options
            .iter()
            .any(|option| !option.targets.is_empty());
        if targeting {
            return request
                .options
                .iter()
                .position(|option| option.targets.is_empty() != self.target)
                .ok_or_else(|| EngineError::new("the wanted declaration is offered"));
        }
        Ok(if self.last {
            request.options.len() - 1
        } else {
            0
        })
    }
}

/// The creature enters over an opponent's creature spell, and its trigger
/// resolves.
fn enters_over_a_creature_spell(provider: &mut Chooses, spell_on_stack: bool) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![permanent("whale", WHALE)];
    engine.state.players[1].library =
        vec![creature("low", "player-1"), creature("high", "player-1")];
    if spell_on_stack {
        engine.state.stack.push(StackObject {
            id: "stack:bear".to_string(),
            controller: "player-1".to_string(),
            card: creature("bear", "player-1"),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        });
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let (player, index) = engine.permanent_position("whale").expect("it entered");
    let whale = engine.state.players[player].battlefield[index].clone();
    let before = engine.state.stack.len();
    engine.enqueue_enter_battlefield_triggers(&whale);
    engine
        .check_state_based_actions_with_provider(Some(provider))
        .expect("the trigger is placed");
    if engine.state.stack.len() > before {
        engine
            .resolve_top_stack(provider)
            .expect("the entry trigger resolves");
    }
    engine
}

#[test]
fn the_owner_puts_the_chosen_spell_on_the_top_or_the_bottom() {
    let mut ends = Vec::new();
    for last in [false, true] {
        let mut provider = Chooses { target: true, last };
        let engine = enters_over_a_creature_spell(&mut provider, true);
        assert!(engine.state.stack.is_empty(), "the spell left the stack");
        let library = &engine.state.players[1].library;
        assert_eq!(library.len(), 3);
        assert_ne!(library[1].instance_id, "bear", "never in the middle");
        ends.push(library[0].instance_id == "bear");
    }
    ends.sort_unstable();
    assert_eq!(ends, [false, true], "each end is one of the choices");
}

#[test]
fn no_chosen_target_leaves_every_spell_and_library_alone() {
    for spell_on_stack in [true, false] {
        let mut provider = Chooses {
            target: false,
            last: false,
        };
        let engine = enters_over_a_creature_spell(&mut provider, spell_on_stack);
        assert_eq!(engine.state.stack.len(), usize::from(spell_on_stack));
        assert_eq!(engine.state.players[1].library.len(), 2);
        assert!(engine.permanent_position("whale").is_some());
    }
}

#[test]
fn the_source_and_the_stunned_target_go_to_their_own_owners_libraries() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].battlefield = vec![
        permanent("swimmer", SWIMMER),
        mana_source("island", "Basic Land - Island", "{U}", None),
        mana_source("isle", "Basic Land - Island", "{U}", None),
    ];
    let mut stunned = creature("stunned", "player-1");
    stunned.counters.insert("stun".to_string(), 1);
    engine.state.players[1].battlefield = vec![stunned, creature("awake", "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let activations = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("swimmer")
        })
        .collect::<Vec<_>>();
    assert!(!activations.is_empty(), "the ability is offered");
    for action in &activations {
        assert!(action.targets.values().all(|target| matches!(
            target,
            TargetRef::Permanent { instance_id } if instance_id == "stunned"
        )));
    }
    let mut provider = Chooses {
        target: true,
        last: false,
    };
    engine
        .apply_priority_action(&activations[0], &mut provider)
        .expect("the ability is activated");
    let events_before = engine.state.events.len();
    engine
        .resolve_top_stack(&mut provider)
        .expect("the ability resolves");
    assert!(holds(&engine.state.players[0].library, "swimmer"));
    assert!(holds(&engine.state.players[1].library, "stunned"));
    assert!(engine.permanent_position("awake").is_some());
    let mut shuffled = engine.state.events[events_before..]
        .iter()
        .filter(|event| event.kind == "zoneShuffled")
        .filter_map(|event| event.player_id.clone())
        .collect::<Vec<_>>();
    shuffled.sort();
    assert_eq!(shuffled, ["player-0", "player-1"]);
}

#[test]
fn the_cards_exiled_with_the_creature_enter_when_it_dies() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![permanent("keeper", KEEPER)];
    engine.state.players[0].graveyard = vec![creature("kept", "player-0")];
    // Exiled by something else: no card of the creature's own collection.
    engine.state.players[0].exile = vec![creature("stranger", "player-0")];
    let land = test_instance("land", test_definition("land", "Land"), "player-0");
    engine.state.players[0].battlefield.push(land.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut provider = Chooses {
        target: true,
        last: false,
    };
    engine.enqueue_enter_battlefield_triggers(&land);
    engine
        .resolve_top_stack(&mut provider)
        .expect("landfall resolves");
    assert!(holds(&engine.state.players[0].exile, "kept"));

    engine
        .move_permanent_to_graveyard("keeper", "destroyed")
        .expect("the creature dies");
    engine
        .check_state_based_actions_with_provider(Some(&mut provider))
        .expect("the trigger is placed");
    engine
        .resolve_top_stack(&mut provider)
        .expect("the dies trigger resolves");
    assert_eq!(
        engine.permanent_position("kept").map(|(player, _)| player),
        Some(0)
    );
    assert!(holds(&engine.state.players[0].exile, "stranger"));
    assert!(engine.permanent_position("stranger").is_none());
    assert!(holds(&engine.state.players[0].graveyard, "keeper"));
}

const REVELER: &str = "When this creature enters, draw a card, then discard a card. If you discard a land card this way, put it from your graveyard onto the battlefield tapped.";
const EXILER: &str = "If a card would be put into a graveyard from anywhere, exile it instead.";

/// The creature enters with an empty hand: the drawn card is the discarded
/// one, and the entry trigger resolves.
fn enters_and_discards(type_line: &str, graveyards_exile: bool) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[0].hand.clear();
    engine.state.players[0].battlefield = vec![permanent("reveler", REVELER)];
    if graveyards_exile {
        engine.state.players[1].battlefield = vec![permanent("exiler", EXILER)];
    }
    engine.state.players[0].library = vec![test_instance(
        "drawn",
        test_definition("drawn", type_line),
        "player-0",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let (player, index) = engine.permanent_position("reveler").expect("it entered");
    let reveler = engine.state.players[player].battlefield[index].clone();
    let mut provider = Chooses {
        target: false,
        last: false,
    };
    engine.enqueue_enter_battlefield_triggers(&reveler);
    engine
        .check_state_based_actions_with_provider(Some(&mut provider))
        .expect("the trigger is placed");
    engine
        .resolve_top_stack(&mut provider)
        .expect("the entry trigger resolves");
    engine
}

#[test]
fn the_pronoun_after_a_discard_moves_the_discarded_card() {
    // CR 608.2c: `it` is the land discarded this way, not the source.
    let engine = enters_and_discards("Land", false);
    let (player, index) = engine
        .permanent_position("drawn")
        .expect("the discarded land entered");
    assert_eq!(player, 0);
    assert!(engine.state.players[player].battlefield[index].tapped);
    assert!(!holds(&engine.state.players[0].graveyard, "drawn"));
    assert!(engine.permanent_position("reveler").is_some());
}

#[test]
fn a_discarded_card_of_another_type_stays_in_the_graveyard() {
    let engine = enters_and_discards("Creature - Bear", false);
    assert!(holds(&engine.state.players[0].graveyard, "drawn"));
    assert!(engine.permanent_position("drawn").is_none());
    assert!(engine.permanent_position("reveler").is_some());
}

#[test]
fn a_discarded_land_exiled_instead_is_not_put_from_the_graveyard() {
    // CR 400.7, 614.6: the card never reached the graveyard it would be
    // moved from.
    let engine = enters_and_discards("Land", true);
    assert!(holds(&engine.state.players[0].exile, "drawn"));
    assert!(engine.permanent_position("drawn").is_none());
    assert!(engine.permanent_position("reveler").is_some());
}
