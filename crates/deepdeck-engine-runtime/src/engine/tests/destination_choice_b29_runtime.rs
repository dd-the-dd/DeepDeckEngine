//! Real Oracle text -> primitive IR -> engine behavior for the batch-29
//! per-card destination choice (`put the chosen cards onto the battlefield
//! or into your hand`, CR 608.2d): the performer partitions the moved cards
//! among the written destinations with the shared card selection, and every
//! part is moved by the shared card mover. The parser side is pinned by the
//! parser fixture `destination-choice-batch29.json`.
use super::*;

const GREEN_SUNS_TWILIGHT: &str = "Reveal the top X plus one cards of your library. Choose a creature card and/or a land card from among them. Put those cards into your hand and the rest on the bottom of your library in a random order. If X is 5 or more, instead put the chosen cards onto the battlefield or into your hand and the rest on the bottom of your library in a random order.";

/// Answers each card selection, in request order, with the option that
/// selects exactly the wanted instance ids; records every selection's ids.
struct SelectExactly {
    wanted: Vec<Vec<String>>,
    requests: usize,
}

impl DecisionProvider for SelectExactly {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if !matches!(request.choice, Some(DecisionChoice::CardSelection { .. })) {
            return Ok(0);
        }
        let mut wanted = self
            .wanted
            .get(self.requests)
            .cloned()
            .ok_or_else(|| EngineError::new("an unexpected card selection"))?;
        wanted.sort();
        self.requests += 1;
        request
            .options
            .iter()
            .position(|option| {
                option.decisions.values().any(|value| {
                    value.as_array().is_some_and(|ids| {
                        let mut ids = ids
                            .iter()
                            .filter_map(|id| id.as_str().map(str::to_string))
                            .collect::<Vec<_>>();
                        ids.sort();
                        ids == wanted
                    })
                })
            })
            .ok_or_else(|| EngineError::new("no option selects the wanted cards"))
    }
}

fn definition(id: &str, type_line: &str) -> CardDefinition {
    let mut definition = test_definition(id, type_line);
    definition.name = id.to_string();
    definition
}

fn engine() -> GameEngine {
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        2909,
    )
    .unwrap();
    engine.state.step = GameStep::PrecombatMain;
    engine
}

fn spell_rule() -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Green Sun's Twilight".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{X}{G}".to_string()),
        oracle_text: Some(GREEN_SUNS_TWILIGHT.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

/// Resolves the spell with `x` over a library of exactly `x + 1` cards
/// holding one creature, one land and fillers; the provider answers the
/// card selections with `wanted` (instance ids by short name).
fn resolve(x: i64, wanted: &[&[&str]]) -> GameEngine {
    let rule = spell_rule();
    let mut engine = engine();
    let creature = definition("bear", "Creature — Bear");
    let land = definition("forest", "Basic Land — Forest");
    let filler = definition("spark", "Instant");
    let library = std::iter::once(card_instance("player-0", &creature, 1))
        .chain(std::iter::once(card_instance("player-0", &land, 2)))
        .chain((0..(x - 1) as usize).map(|index| card_instance("player-0", &filler, 10 + index)))
        .collect::<Vec<_>>();
    let id_of = |name: &str| {
        library
            .iter()
            .find(|card| card.definition.id == name)
            .map(|card| card.instance_id.clone())
            .expect("a library card")
    };
    let wanted = wanted
        .iter()
        .map(|names| names.iter().map(|name| id_of(name)).collect())
        .collect();
    engine.state.players[0].library = library;
    engine.state.players[0].hand.clear();
    let spell = card_instance("player-0", &definition("twilight", "Sorcery"), 900);
    let stack = StackObject {
        id: "stack:twilight".to_string(),
        controller: "player-0".to_string(),
        card: spell,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::from([("xValue".to_string(), json!(x))]),
        targets: BTreeMap::new(),
    };
    let mut provider = SelectExactly {
        wanted,
        requests: 0,
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::from([("xValue".to_string(), json!(x))]),
        &mut provider,
    )
    .expect("the compiled program executes");
    engine
}

fn holds(cards: &[CardInstance], name: &str) -> bool {
    cards.iter().any(|card| card.definition.id == name)
}

/// X = 5: the chosen creature goes onto the battlefield and the chosen land
/// into the hand, each by the performer's destination choice; the rest go
/// to the bottom of the library.
#[test]
fn x_five_puts_each_chosen_card_where_its_destination_choice_says() {
    let engine = resolve(5, &[&["bear", "forest"], &["bear"]]);
    let player = &engine.state.players[0];
    assert!(holds(&player.battlefield, "bear"));
    assert!(holds(&player.hand, "forest"));
    assert!(!holds(&player.battlefield, "forest"));
    assert_eq!(player.library.len(), 4);
    assert!(
        player
            .library
            .iter()
            .all(|card| card.definition.id == "spark")
    );
}

/// X = 4: no destination choice is offered; both chosen cards go to the
/// hand and the rest to the bottom of the library.
#[test]
fn x_four_puts_both_chosen_cards_into_the_hand() {
    let engine = resolve(4, &[&["bear", "forest"]]);
    let player = &engine.state.players[0];
    assert!(holds(&player.hand, "bear"));
    assert!(holds(&player.hand, "forest"));
    assert!(player.battlefield.is_empty());
    assert_eq!(player.library.len(), 3);
}
