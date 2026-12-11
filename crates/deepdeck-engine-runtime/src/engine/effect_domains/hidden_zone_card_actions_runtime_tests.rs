//! Runtime proofs of the batch-21 hidden-zone card actions: a reveal-until
//! whose stop query compares each revealed card with the mana value of an
//! object an earlier instruction of the resolution produced (CR 701.20a,
//! 608.2h), and the typed empty card collection a one-branch conditional
//! binds before its branch so a later reader of the branch's observation
//! names no card when the branch was not taken (CR 608.2c).
use super::super::super::*;

/// Casts the first offered card, else finishes.
struct CastFirst;

impl DecisionProvider for CastFirst {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|action| action.kind == ActionKind::CastSpell)
            .or_else(|| {
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::ChooseResolution)
            })
            .ok_or_else(|| EngineError::new("the request offers neither a cast nor a finish"))
    }
}

fn definition(id: &str, type_line: &str, mana_cost: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        is_commander: false,
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        mana_cost: mana_cost.to_string(),
        name: id.to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        rules: Vec::new(),
        type_line: type_line.to_string(),
    }
}

fn engine(seed: u64) -> GameEngine {
    let filler = definition("library-filler", "Basic Land - Forest", "");
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            players: (0..2)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 6],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        seed,
    )
    .expect("hidden-zone card action test setup is valid");
    engine.state.step = GameStep::PrecombatMain;
    engine
}

fn instance(owner: &str, id: &str, definition: CardDefinition) -> CardInstance {
    let mut card = card_instance(owner, &definition, 0);
    card.instance_id = id.to_string();
    card
}

fn source_stack(engine: &GameEngine) -> StackObject {
    StackObject {
        id: "stack:hidden-zone-source".to_string(),
        controller: "player-0".to_string(),
        card: card_instance(
            &engine.state.players[0].id,
            &definition(
                "hidden-zone-source",
                "Legendary Creature - Beast",
                "{2}{B}{R}",
            ),
            0,
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// `you may sacrifice another creature. If you do, reveal cards from the
/// top of your library until you reveal a nonlegendary creature card with
/// lesser mana value`: the stop query reads the sacrificed creature's mana
/// value once; a creature card with a greater mana value is revealed and
/// passed over, and the reveal stops on the first lesser one.
#[test]
fn a_reveal_until_stops_on_a_card_with_lesser_mana_value_than_a_bound_object() {
    let mut engine = engine(2101);
    engine.state.players[0].graveyard.push(instance(
        "player-0",
        "sacrificed-creature",
        definition("sacrificed-creature", "Creature - Beast", "{2}{B}"),
    ));
    // The library top is its last element.
    let library = &mut engine.state.players[0].library;
    library.push(instance(
        "player-0",
        "lesser-creature",
        definition("lesser-creature", "Creature - Elf", "{1}{G}"),
    ));
    library.push(instance(
        "player-0",
        "greater-creature",
        definition("greater-creature", "Creature - Giant", "{4}{G}"),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let reveal = json!({
        "kind": "revealFromTopUntilCount",
        "zone": {"kind": "library", "player": {"kind": "controllerOf", "object": {"kind": "self"}}},
        "count": {"kind": "integer", "value": 1},
        "where": {"kind": "and", "operands": [
            {"kind": "cardTypeContains", "value": "Creature"},
            {"kind": "compare", "operator": "<",
                "left": {"kind": "manaValueOf", "object": {"kind": "candidate"}},
                "right": {"kind": "manaValueOf",
                    "object": {"kind": "singleBoundObject", "binding": "actionResult:0"}}},
        ]},
        "bind": "revealedCards",
    });
    assert!(effect_supported(&reveal), "{reveal}");
    let stack = source_stack(&engine);
    let mut bindings = BTreeMap::from([(
        "actionResult:0".to_string(),
        RuntimeBinding::Objects(vec!["sacrificed-creature".to_string()]),
    )]);
    engine
        .execute_effects(
            &json!([reveal]),
            &stack,
            &mut bindings,
            &mut BTreeMap::new(),
            &mut CastFirst,
        )
        .expect("the reveal-until resolves");
    let Some(RuntimeBinding::Objects(revealed)) = bindings.get("revealedCards") else {
        panic!("the reveal binds the revealed cards");
    };
    assert_eq!(
        revealed,
        &vec![
            "greater-creature".to_string(),
            "lesser-creature".to_string()
        ],
        "the greater creature is revealed and passed over; the lesser one stops the reveal"
    );
}

/// `If you control an outlaw, exile the top card of your library. Until the
/// end of your next turn, you may play that card.`: on the path where the
/// condition was false, the branch's exile binding still holds the typed
/// empty card collection bound before the conditional, so the later
/// permission grants nothing instead of failing on an unbound name.
#[test]
fn an_untaken_branch_leaves_its_observation_bound_to_no_card() {
    let mut engine = engine(2102);
    engine.state.players[0].exile.push(instance(
        "player-0",
        "unrelated-exiled-card",
        definition("unrelated-exiled-card", "Sorcery", "{1}{R}"),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let exile = json!({"kind": "cardsInZone",
        "zone": {"kind": "exile", "player": {"kind": "controllerOf", "object": {"kind": "self"}}}});
    let empty = json!({"kind": "bind", "id": "exiledCards:0",
        "value": {"kind": "setDifference", "left": exile.clone(), "right": exile}});
    assert!(effect_supported(&empty), "{empty}");
    let cast = json!({
        "kind": "castAnyNumber",
        "player": {"kind": "controllerOf", "object": {"kind": "self"}},
        "cards": {"kind": "boundObjects", "binding": "exiledCards:0"},
        "where": {"kind": "canBeCastAsSpell"},
        "timing": {"kind": "duringResolution"},
        "withoutPayingManaCost": true,
        "alternativeCostsAllowed": false,
        "additionalCostsApply": true,
        "variableManaValue": {"kind": "integer", "value": 0},
        "maximum": {"kind": "integer", "value": 1},
        "bind": "castCards",
    });
    let stack = source_stack(&engine);
    let mut bindings = BTreeMap::new();
    engine
        .execute_effects(
            &json!([empty, cast]),
            &stack,
            &mut bindings,
            &mut BTreeMap::new(),
            &mut CastFirst,
        )
        .expect("the reader of an untaken branch's observation resolves");
    assert!(
        matches!(bindings.get("exiledCards:0"), Some(RuntimeBinding::Objects(cards)) if cards.is_empty()),
        "the observation names no card"
    );
    assert!(engine.state.stack.is_empty(), "no card was cast");
    assert_eq!(
        engine.state.players[0].exile.len(),
        1,
        "an exiled card the branch did not observe is not offered"
    );
}
