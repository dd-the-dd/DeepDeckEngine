//! Runtime proofs of the static frame family: keyword-action contribution
//! (CR 702.122), a base power and toughness evaluated per affected object
//! (CR 613.4b, 611.3a) and an entry as a copy (CR 614.1c, 707.9).
use super::*;

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (!request.options.is_empty())
            .then_some(0)
            .ok_or_else(|| EngineError::new("static frame test decision has no option"))
    }
}

fn definition(
    id: &str,
    type_line: &str,
    mana_cost: &str,
    stats: Option<(&str, &str)>,
) -> CardDefinition {
    CardDefinition {
        id: id.into(),
        name: id.into(),
        type_line: type_line.into(),
        mana_cost: mana_cost.into(),
        power: stats.map(|(power, _)| power.into()),
        toughness: stats.map(|(_, toughness)| toughness.into()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules: Vec::new(),
    }
}

fn game() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Enchantment", "{1}", None); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        702,
    )
    .unwrap()
}

fn static_rule(modifiers: Vec<Value>) -> Value {
    json!({
        "kind": "staticAbility",
        "source": {"kind": "self"},
        "activeWhile": {"kind": "inZone", "object": {"kind": "self"}, "zone": {"kind": "battlefield"}},
        "modifiers": modifiers,
    })
}

fn put(e: &mut GameEngine, owner: usize, mut d: CardDefinition, rules: Vec<Value>) -> String {
    d.rules = rules;
    for rule in &d.rules {
        assert!(battlefield_static_rule_supported(rule), "{rule}");
    }
    let mut card = card_instance(
        &format!("player-{owner}"),
        &d,
        300 + e.state.players[owner].battlefield.len(),
    );
    e.prepare_battlefield_entry_identity(&mut card);
    let instance_id = card.instance_id.clone();
    e.state.players[owner].battlefield.push(card);
    instance_id
}

fn find(e: &GameEngine, instance_id: &str) -> CardInstance {
    e.state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == instance_id)
        .cloned()
        .expect("permanent on the battlefield")
}

/// `This creature crews Vehicles using its toughness rather than its
/// power.` (Giant Ox): the crew cost reads its toughness; another keyword
/// action (saddle) still reads its power.
#[test]
fn crew_contribution_uses_toughness_for_the_named_action_only() {
    let mut e = game();
    let ox = put(
        &mut e,
        0,
        definition("ox", "Creature - Ox", "{1}{W}", Some(("0", "4"))),
        vec![static_rule(vec![json!({
            "kind": "keywordActionContribution",
            "objects": {"kind": "self"},
            "actions": ["crew"],
            "contribution": {"kind": "toughnessInsteadOfPower"},
        })])],
    );
    let ox = find(&e, &ox);
    let crew = json!({"keywordProvenance": {"keyword": "crew"}});
    let saddle = json!({"keywordProvenance": {"keyword": "saddle"}});
    assert_eq!(e.keyword_cost_power(&crew, &ox), 4);
    assert_eq!(e.keyword_cost_power(&saddle, &ox), 0);
}

/// `as though its power were 2 greater` composes after the toughness basis
/// and leaves the permanent's own power unchanged.
#[test]
fn crew_power_bonus_changes_only_the_keyword_read() {
    let mut e = game();
    let pilot = put(
        &mut e,
        0,
        definition(
            "pilot",
            "Creature - Human Pilot",
            "{1}{W}",
            Some(("1", "1")),
        ),
        vec![static_rule(vec![json!({
            "kind": "keywordActionContribution",
            "objects": {"kind": "self"},
            "actions": ["crew", "saddle"],
            "contribution": {"kind": "powerBonus", "amount": 2},
        })])],
    );
    let pilot = find(&e, &pilot);
    let crew = json!({"keywordProvenance": {"keyword": "crew"}});
    assert_eq!(e.keyword_cost_power(&crew, &pilot), 3);
    assert_eq!(e.current_power(&pilot), 1);
}

/// `has base power and base toughness each equal to its mana value`
/// (Opalescence): each affected object gets its own mana value; the source
/// is excluded.
#[test]
fn base_power_toughness_equals_each_affected_objects_mana_value() {
    let mut e = game();
    let opalescence = put(
        &mut e,
        0,
        definition(
            "opalescence",
            "Enchantment Creature",
            "{2}{W}{W}",
            Some(("9", "9")),
        ),
        vec![static_rule(vec![json!({
            "kind": "setBasePowerToughness",
            "objects": {
                "kind": "permanents",
                "where": {"kind": "cardTypeContains", "value": "Enchantment"},
                "excludeSource": true,
            },
            "power": {"kind": "manaValueOf", "object": {"kind": "affectedObject"}},
            "toughness": {"kind": "manaValueOf", "object": {"kind": "affectedObject"}},
        })])],
    );
    let three = put(
        &mut e,
        1,
        definition("three", "Enchantment Creature", "{2}{G}", Some(("1", "1"))),
        vec![],
    );
    let five = put(
        &mut e,
        0,
        definition(
            "five",
            "Enchantment Creature",
            "{3}{U}{U}",
            Some(("1", "1")),
        ),
        vec![],
    );
    let three = find(&e, &three);
    let five = find(&e, &five);
    let source = find(&e, &opalescence);
    assert_eq!(
        (e.current_power(&three), e.layered_toughness(&three)),
        (3, 3)
    );
    assert_eq!((e.current_power(&five), e.layered_toughness(&five)), (5, 5));
    assert_eq!(e.current_power(&source), 9, "the source is excluded");
}

/// `Each noncreature artifact is an artifact creature with power and
/// toughness each equal to its mana value.` (March of the Machines): the
/// layer-4 creature type must not remove the object from the layer-7b set
/// that the same static ability affects (CR 613.6).
#[test]
fn type_change_and_base_stats_of_one_ability_affect_the_same_objects() {
    let mut e = game();
    let noncreature_artifact = json!({
        "kind": "permanents",
        "where": {"kind": "and", "operands": [
            {"kind": "not", "operand": {"kind": "cardTypeContains", "value": "Creature"}},
            {"kind": "cardTypeContains", "value": "Artifact"},
        ]},
    });
    put(
        &mut e,
        0,
        definition("march", "Enchantment", "{3}{U}", None),
        vec![static_rule(vec![
            json!({"kind": "addCardType", "cardType": "Artifact", "objects": noncreature_artifact}),
            json!({"kind": "addCardType", "cardType": "Creature", "objects": noncreature_artifact}),
            json!({
                "kind": "setBasePowerToughness",
                "objects": noncreature_artifact,
                "power": {"kind": "manaValueOf", "object": {"kind": "affectedObject"}},
                "toughness": {"kind": "manaValueOf", "object": {"kind": "affectedObject"}},
            }),
        ])],
    );
    let rock = put(
        &mut e,
        1,
        definition("rock", "Artifact", "{3}", None),
        vec![],
    );
    let rock = find(&e, &rock);
    assert!(e.permanent_is_creature(&rock));
    assert_eq!((e.current_power(&rock), e.layered_toughness(&rock)), (3, 3));
}

/// `Creatures you control enter as a copy of this creature.` (Essence of
/// the Wild): the entering creature of the controller takes the source's
/// copiable values; an opponent's creature enters unchanged.
#[test]
fn controlled_creatures_enter_as_a_copy_of_the_source() {
    let mut e = game();
    put(
        &mut e,
        0,
        definition(
            "essence",
            "Creature - Avatar",
            "{3}{G}{G}{G}",
            Some(("6", "6")),
        ),
        vec![static_rule(vec![json!({
            "kind": "permanentsEnterAsCopy",
            "objects": {
                "kind": "permanents",
                "controller": {"kind": "controllerOf", "object": {"kind": "self"}},
                "where": {"kind": "cardTypeContains", "value": "Creature"},
            },
            "copyOf": {"kind": "self"},
        })])],
    );
    let bear = definition("bear", "Creature - Bear", "{1}{G}", Some(("2", "2")));
    let mut entering = card_instance("player-0", &bear, 400);
    e.apply_outer_enter_replacements_with_decisions(
        &mut entering,
        &mut FirstOption,
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(entering.definition.name, "essence");
    assert_eq!(entering.definition.power.as_deref(), Some("6"));
    assert_eq!(
        entering
            .printed_definition
            .as_ref()
            .map(|printed| printed.name.as_str()),
        Some("bear")
    );
    let mut opposing = card_instance("player-1", &bear, 401);
    e.apply_outer_enter_replacements_with_decisions(
        &mut opposing,
        &mut FirstOption,
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(opposing.definition.name, "bear");
}
