//! Real Oracle text -> primitive IR -> engine behavior for the batch-29
//! per-card destination choice (`put that card onto the battlefield or into
//! your hand`, CR 608.2d): the performer partitions the moved cards among
//! the written destinations with the shared card selection, and every part
//! is moved by the shared card mover. The parser side is pinned by the
//! parser fixture `destination-choice-batch29.json`.
use super::*;

/// The fixture sibling of the batch: an exile-until producer whose stop
/// card is put onto the battlefield or into its owner's hand.
const REVEALED_UNTIL: &str = "Exile cards from the top of your library until you exile a nonland permanent card. Put that card onto the battlefield or into your hand.";

/// Green Sun's Twilight chooses `a creature card and/or a land card`: one
/// choice of at most one card per phrase, at least one card in all, before
/// the per-card destination choice.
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

fn parse(name: &str, mana_cost: &str, text: &str) -> crate::oracle::OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    })
}

fn spell_rule(name: &str, mana_cost: &str, text: &str) -> Value {
    let parsed = parse(name, mana_cost, text);
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

/// Resolves `rule` with X = `x` over `library` (its top is its last card);
/// the provider answers the card selections, in request order, with
/// `wanted` (card ids by definition name).
fn resolve(
    rule: &Value,
    x: i64,
    library: Vec<CardInstance>,
    wanted: &[&[&str]],
) -> (GameEngine, usize) {
    let mut engine = engine();
    let wanted = wanted
        .iter()
        .map(|names| {
            names
                .iter()
                .map(|name| {
                    library
                        .iter()
                        .find(|card| card.definition.id == *name)
                        .map(|card| card.instance_id.clone())
                        .expect("a library card")
                })
                .collect()
        })
        .collect();
    engine.state.players[0].library = library;
    engine.state.players[0].hand.clear();
    let spell = card_instance("player-0", &definition("spell", "Sorcery"), 900);
    let decisions = BTreeMap::from([("xValue".to_string(), json!(x))]);
    let stack = StackObject {
        id: "stack:spell".to_string(),
        controller: "player-0".to_string(),
        card: spell,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: decisions.clone(),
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
        &mut decisions.clone(),
        &mut provider,
    )
    .expect("the compiled program executes");
    (engine, provider.requests)
}

fn holds(cards: &[CardInstance], name: &str) -> bool {
    cards.iter().any(|card| card.definition.id == name)
}

/// Two fillers above one creature above one filler.
fn revealed_until_library() -> Vec<CardInstance> {
    let creature = definition("bear", "Creature — Bear");
    let filler = definition("spark", "Instant");
    vec![
        card_instance("player-0", &filler, 12),
        card_instance("player-0", &creature, 1),
        card_instance("player-0", &filler, 11),
        card_instance("player-0", &filler, 10),
    ]
}

/// Choosing the card for the first destination puts it onto the
/// battlefield; the cards exiled before it stay in exile.
#[test]
fn the_chosen_card_goes_to_the_first_written_destination() {
    let rule = spell_rule("Revealed Until", "{2}{G}", REVEALED_UNTIL);
    let (engine, requests) = resolve(&rule, 0, revealed_until_library(), &[&["bear"]]);
    assert_eq!(requests, 1, "one destination choice");
    let player = &engine.state.players[0];
    assert!(holds(&player.battlefield, "bear"));
    assert!(!holds(&player.hand, "bear"));
    assert_eq!(player.exile.len(), 2);
    assert_eq!(player.library.len(), 1);
}

/// Leaving the card unchosen puts it into the other destination.
#[test]
fn an_unchosen_card_goes_to_the_other_written_destination() {
    let rule = spell_rule("Revealed Until", "{2}{G}", REVEALED_UNTIL);
    let (engine, requests) = resolve(&rule, 0, revealed_until_library(), &[&[]]);
    assert_eq!(requests, 1, "one destination choice");
    let player = &engine.state.players[0];
    assert!(holds(&player.hand, "bear"));
    assert!(player.battlefield.is_empty());
    assert_eq!(player.exile.len(), 2);
}

/// The top `x + 1` cards: one creature, one land and fillers.
fn twilight_library(x: i64) -> Vec<CardInstance> {
    let creature = definition("bear", "Creature — Bear");
    let land = definition("forest", "Basic Land — Forest");
    let filler = definition("spark", "Instant");
    std::iter::once(card_instance("player-0", &creature, 1))
        .chain(std::iter::once(card_instance("player-0", &land, 2)))
        .chain((0..(x - 1) as usize).map(|index| card_instance("player-0", &filler, 10 + index)))
        .collect()
}

/// X = 5: one choice per phrase (the creature, then the land), then the
/// destination choice: the creature onto the battlefield, the land into
/// the hand; the rest go to the bottom of the library.
#[test]
fn x_five_puts_each_chosen_card_where_its_destination_choice_says() {
    let rule = spell_rule("Green Sun's Twilight", "{X}{G}", GREEN_SUNS_TWILIGHT);
    let (engine, requests) = resolve(
        &rule,
        5,
        twilight_library(5),
        &[&["bear"], &["forest"], &["bear"]],
    );
    assert_eq!(requests, 3, "two phrase choices and one destination choice");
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

/// X = 4: no destination choice; the one chosen card goes to the hand. A
/// player who declines the creature must take the land: `and/or` chooses
/// at least one card, so the land phrase's choice of the one land is
/// forced and asks nothing.
#[test]
fn x_four_puts_the_chosen_land_into_the_hand() {
    let rule = spell_rule("Green Sun's Twilight", "{X}{G}", GREEN_SUNS_TWILIGHT);
    let (engine, requests) = resolve(&rule, 4, twilight_library(4), &[&[]]);
    assert_eq!(requests, 1, "only the creature phrase is a choice");
    let player = &engine.state.players[0];
    assert!(holds(&player.hand, "forest"));
    assert!(!holds(&player.hand, "bear"));
    assert!(player.battlefield.is_empty());
    assert_eq!(player.library.len(), 4);
}

/// Declining both phrases is no legal answer when a card can be chosen.
#[test]
fn declining_every_phrase_is_refused_when_a_card_can_be_chosen() {
    let rule = spell_rule("Green Sun's Twilight", "{X}{G}", GREEN_SUNS_TWILIGHT);
    let mut engine = engine();
    // Two lands among the revealed cards: declining the creature leaves a
    // choice of one of them.
    let mut library = twilight_library(4);
    library[2] = card_instance("player-0", &definition("island", "Basic Land — Island"), 3);
    engine.state.players[0].library = library;
    let mut provider = SelectExactly {
        wanted: vec![Vec::new(), Vec::new()],
        requests: 0,
    };
    let spell = card_instance("player-0", &definition("spell", "Sorcery"), 900);
    let decisions = BTreeMap::from([("xValue".to_string(), json!(4))]);
    let stack = StackObject {
        id: "stack:spell".to_string(),
        controller: "player-0".to_string(),
        card: spell,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: decisions.clone(),
        targets: BTreeMap::new(),
    };
    let error = execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut decisions.clone(),
        &mut provider,
    )
    .expect_err("a land must be chosen");
    assert!(error.to_string().contains("no option selects"), "{error}");
}
