//! Runtime proofs of the batch-21 condition antecedents and this-way atoms,
//! on the IR the Oracle compiler lowers them to:
//!
//! - a distributive static subject's per-member condition (`Each land gets
//!   +2/+2 as long as it's a creature`, CR 611.3a) is a filter on the
//!   affected permanents, never a gate on the whole ability;
//! - a preposed replacing conditional (`Threshold — If there are seven or
//!   more cards in your graveyard, instead draw three cards.`, CR 608.2c)
//!   performs exactly one of its two branches;
//! - a card move onto the battlefield restated by `if an artifact enters
//!   this way` (CR 110.2, 400.7) counts the permanents that move bound.
use super::super::*;

fn definition(id: &str, type_line: &str) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id,
        "name": id,
        "typeLine": type_line,
        "manaCost": "{0}",
        "power": "2",
        "toughness": "2",
        "rules": [],
    }))
    .unwrap()
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Instant");
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("p{index}"),
                    name: format!("P{index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        2121,
    )
    .unwrap()
}

fn controller() -> Value {
    json!({"kind": "controllerOf", "object": {"kind": "self"}})
}

fn type_is(value: &str) -> Value {
    json!({"kind": "cardTypeContains", "value": value})
}

fn add_permanent(engine: &mut GameEngine, id: &str, type_line: &str, rules: Vec<Value>) {
    let mut definition = definition(id, type_line);
    definition.rules = rules;
    let mut card = card_instance(
        "p0",
        &definition,
        engine.state.players[0].battlefield.len() + 500,
    );
    engine.prepare_battlefield_entry_identity(&mut card);
    engine.state.players[0].battlefield.push(card);
}

fn power_of(engine: &GameEngine, id: &str) -> i32 {
    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.definition.id == id)
        .expect("the permanent is on the battlefield")
        .clone();
    engine.current_power(&permanent)
}

#[test]
fn a_distributed_member_condition_filters_the_affected_permanents() {
    // `Each land gets +2/+2 as long as it's a creature.`: the member
    // predicate is intersected with the affected lands; no rule condition.
    let surge = json!({
        "kind": "staticAbility",
        "source": {"kind": "self"},
        "activeWhile": {"kind": "inZone", "object": {"kind": "self"},
            "zone": {"kind": "battlefield"}},
        "modifiers": [{
            "kind": "modifyPowerToughness",
            "objects": {"kind": "permanents", "where": {"kind": "and",
                "operands": [type_is("Land"), type_is("Creature")]}},
            "power": {"kind": "integer", "value": 2},
            "toughness": {"kind": "integer", "value": 2},
        }],
    });
    let mut engine = engine();
    add_permanent(&mut engine, "surge", "Enchantment", vec![surge]);
    add_permanent(
        &mut engine,
        "animated-land",
        "Land Creature — Forest Dryad",
        vec![],
    );
    add_permanent(&mut engine, "plain-creature", "Creature — Bear", vec![]);
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert_eq!(
        power_of(&engine, "animated-land"),
        4,
        "the land that is a creature gets the bonus"
    );
    assert_eq!(
        power_of(&engine, "plain-creature"),
        2,
        "a creature that is not a land is no member of the subject"
    );
}

/// Answers every resolution choice with the same option index.
struct Choose(usize);

impl DecisionProvider for Choose {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(self.0)
    }
}

fn resolve(engine: &mut GameEngine, effects: Vec<Value>) {
    let mut source = card_instance("p0", &definition("source", "Artifact"), 401);
    engine.prepare_battlefield_entry_identity(&mut source);
    engine.state.players[0].battlefield.push(source.clone());
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine.state.stack.push(StackObject {
        id: "batch21-stack".into(),
        controller: "p0".into(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".into()),
        ability_rule: Some(
            json!({"kind": "activatedAbility", "source": {"kind": "self"},
            "costs": [], "effects": effects}),
        ),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine.resolve_top_stack(&mut Choose(1)).unwrap();
}

fn draw(count: i64) -> Value {
    json!({"kind": "drawCards", "player": controller(),
        "count": {"kind": "integer", "value": count}})
}

/// `Draw two cards. Threshold — If there are seven or more cards in your
/// graveyard, instead draw three cards.` as the replacing parent lowers it.
fn threshold_instead() -> Vec<Value> {
    vec![json!({
        "kind": "conditional",
        "condition": {"kind": "compare",
            "left": {"kind": "countCards", "where": null,
                "zone": {"kind": "graveyard", "player": controller()}},
            "operator": ">=",
            "right": {"kind": "integer", "value": 7}},
        "then": [draw(3)],
        "else": [draw(2)],
    })]
}

fn fill_graveyard(engine: &mut GameEngine, cards: usize) {
    for index in 0..cards {
        let card = card_instance("p0", &definition("buried", "Instant"), 600 + index);
        engine.state.players[0].graveyard.push(card);
    }
}

#[test]
fn threshold_instead_performs_only_the_replacing_branch() {
    let mut with_threshold = engine();
    fill_graveyard(&mut with_threshold, 7);
    resolve(&mut with_threshold, threshold_instead());
    assert_eq!(
        with_threshold.state.players[0].hand.len(),
        3,
        "seven cards in the graveyard: three cards instead of two, never five"
    );

    let mut without = engine();
    fill_graveyard(&mut without, 6);
    resolve(&mut without, threshold_instead());
    assert_eq!(
        without.state.players[0].hand.len(),
        2,
        "below threshold: only the replaced instruction"
    );
}

/// `Return target artifact card from your graveyard to the battlefield. If
/// an artifact creature enters this way, draw a card.`, with the moved
/// cards chosen from the graveyard by type instead of by target.
fn entered_this_way(moved: &str) -> Vec<Value> {
    vec![
        json!({"kind": "moveCards",
            "cards": {"kind": "cardsInZone",
                "zone": {"kind": "graveyard", "player": controller()},
                "where": type_is(moved)},
            "to": {"kind": "battlefield", "player": controller(), "tapped": false},
            "bind": "movedOntoBattlefield"}),
        json!({
            "kind": "conditional",
            "condition": {"kind": "compare",
                "left": {"kind": "countObjects", "objects": {"kind": "filterObjects",
                    "objects": {"kind": "boundObjects", "binding": "movedOntoBattlefield"},
                    "where": {"kind": "and",
                        "operands": [type_is("Artifact"), type_is("Creature")]}}},
                "operator": ">=",
                "right": {"kind": "integer", "value": 1}},
            "then": [draw(1)],
        }),
    ]
}

#[test]
fn a_permanent_noun_restated_after_a_battlefield_move_reads_the_moved_permanents() {
    let mut engine = engine();
    engine.state.players[0].graveyard.push(card_instance(
        "p0",
        &definition("golem", "Artifact Creature — Golem"),
        701,
    ));
    engine.state.players[0].graveyard.push(card_instance(
        "p0",
        &definition("bear", "Creature — Bear"),
        702,
    ));
    resolve(&mut engine, entered_this_way("Artifact"));
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|permanent| permanent.definition.id == "golem"),
        "the artifact card entered"
    );
    assert_eq!(
        engine.state.players[0].hand.len(),
        1,
        "an artifact creature entered this way"
    );

    // Only the bear moves: an artifact creature already on the battlefield
    // is not one the move put there.
    let mut engine = self::engine();
    add_permanent(
        &mut engine,
        "bystander",
        "Artifact Creature — Golem",
        vec![],
    );
    engine.state.players[0].graveyard.push(card_instance(
        "p0",
        &definition("bear", "Creature — Bear"),
        702,
    ));
    resolve(&mut engine, entered_this_way("Creature"));
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|permanent| permanent.definition.id == "bear"),
        "the creature card entered"
    );
    assert_eq!(
        engine.state.players[0].hand.len(),
        0,
        "no artifact creature entered this way"
    );
}

/// `Return target creature card from your graveyard to the battlefield if
/// its mana value is less than or equal to the number of lands you
/// control.` (batch 44): the referenced object's property is compared, when
/// the condition is checked during resolution (CR 608.2c), with an amount
/// the resolving ability's numeric evaluator reads at that moment.
fn counted_comparison_condition(mana_cost: &str, lands: usize) -> GameEngine {
    let mut engine = engine();
    for index in 0..lands {
        add_permanent(&mut engine, &format!("land-{index}"), "Land", vec![]);
    }
    let mut definition = definition("compared", "Artifact");
    definition.mana_cost = mana_cost.into();
    let mut source = card_instance("p0", &definition, 402);
    engine.prepare_battlefield_entry_identity(&mut source);
    engine.state.players[0].battlefield.push(source.clone());
    engine.admit_explicit_test_fixture_objects().unwrap();
    let condition = json!({
        "kind": "objectMatchesFilter",
        "object": {"kind": "self"},
        "where": {"kind": "compare",
            "left": {"kind": "manaValueOf", "object": {"kind": "candidate"}},
            "operator": "<=",
            "right": {"kind": "countPermanents", "player": controller(),
                "where": type_is("Land")}},
    });
    engine.state.stack.push(StackObject {
        id: "batch44-stack".into(),
        controller: "p0".into(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".into()),
        ability_rule: Some(
            json!({"kind": "activatedAbility", "source": {"kind": "self"},
            "costs": [], "effects": [{"kind": "conditional", "condition": condition,
                "then": [draw(1)]}]}),
        ),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine.resolve_top_stack(&mut Choose(1)).unwrap();
    engine
}

#[test]
fn an_object_condition_compares_its_property_with_a_counted_amount() {
    for (mana_cost, lands, drawn) in [("{3}", 3, 1), ("{3}", 2, 0), ("{1}", 4, 1), ("{4}", 0, 0)] {
        let engine = counted_comparison_condition(mana_cost, lands);
        assert_eq!(
            engine.state.players[0].hand.len(),
            drawn,
            "mana value of {mana_cost} against {lands} lands, counted at resolution"
        );
    }
}
