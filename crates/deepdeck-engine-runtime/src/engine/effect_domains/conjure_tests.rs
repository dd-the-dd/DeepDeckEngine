//! Runtime proofs of the digital card actions as the Oracle compiler lowers
//! them (`digital_card_lowering.rs`): `conjureCards` creates new cards
//! outside the game and the shared `moveCards` brings them in; `seek` is the
//! shared random `chooseCards` over the seeking player's library.
//!
//! - a conjured card put into a hand is an ordinary castable card;
//! - a duplicate keeps the copiable values of its object, never its
//!   counters, status or token-ness;
//! - a seek replays under its seed and is a legal no-op without a match;
//! - a draft conjures only one of the offered cards of the spellbook;
//! - an absent catalog card or spellbook is an explicit error.
use super::super::super::*;
use std::sync::Arc;

const SPELLBOOK_SOURCE: &str = "Drafting Source";
const SPELLBOOK: [&str; 5] = [
    "Book Ash",
    "Book Birch",
    "Book Cedar",
    "Book Elm",
    "Book Oak",
];

/// A card definition source that knows a few named cards and one spellbook.
struct TestCatalog {
    cards: Vec<CardDefinition>,
}

impl CardDefinitionSource for TestCatalog {
    fn name(&self) -> &'static str {
        "conjure-test-catalog"
    }

    fn compile_named_token_definition(
        &self,
        _name: &str,
    ) -> Result<Option<CardDefinition>, String> {
        Ok(None)
    }

    fn compile_named_card_definition(&self, name: &str) -> Result<Option<CardDefinition>, String> {
        Ok(self
            .cards
            .iter()
            .find(|card| card.name.eq_ignore_ascii_case(name.trim()))
            .cloned())
    }

    fn compile_related_token_definition(
        &self,
        _token: &Value,
    ) -> Result<Option<CardDefinition>, String> {
        Ok(None)
    }

    fn builtin_dungeon_definitions(&self) -> Result<&[CardDefinition], String> {
        Ok(&[])
    }

    fn spellbook_card_names(&self, book: &str) -> Result<Option<Vec<String>>, String> {
        Ok(book
            .eq_ignore_ascii_case(SPELLBOOK_SOURCE)
            .then(|| SPELLBOOK.iter().map(|name| (*name).to_string()).collect()))
    }
}

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (!request.options.is_empty())
            .then_some(0)
            .ok_or_else(|| EngineError::new(format!("{} offers no option", request.id)))
    }
}

/// Names a card that is in the spellbook but answers without reading the
/// offer: the engine must refuse it unless it was offered.
struct NamesOutsideTheOffer(String);

impl DecisionProvider for NamesOutsideTheOffer {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }

    fn choose_card_name(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<String, EngineError> {
        Ok(self.0.clone())
    }
}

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
        power: creature.then(|| "2".to_string()),
        rules: Vec::new(),
        toughness: creature.then(|| "2".to_string()),
        type_line: type_line.to_string(),
    }
}

/// An instant whose resolution gains its controller 3 life.
fn spell(name: &str) -> CardDefinition {
    let mut spell = definition(name, "Instant");
    spell.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 3 },
        }],
    })];
    spell
}

fn test_engine(seed: u64) -> GameEngine {
    let mut filler = definition("conjure-filler", "Basic Land - Island");
    filler.power = None;
    filler.toughness = None;
    let catalog = TestCatalog {
        cards: std::iter::once(spell("Conjured Spark"))
            .chain(SPELLBOOK.iter().map(|name| spell(name)))
            .collect(),
    };
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            players: (0..2)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 4],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        seed,
    )
    .expect("conjure test setup is valid")
    .with_card_source(Arc::new(catalog));
    engine.state.step = GameStep::PrecombatMain;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn source_stack(engine: &GameEngine) -> StackObject {
    StackObject {
        id: "stack:conjure-source".to_string(),
        controller: "player-0".to_string(),
        card: card_instance(
            &engine.state.players[0].id,
            &definition(SPELLBOOK_SOURCE, "Creature - Wizard"),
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

/// The creation and the move of `conjure ... into your hand`.
fn conjure_into_hand(source: Value, count: i64) -> Value {
    json!([
        {
            "kind": "conjureCards",
            "id": "conjuredCards1",
            "player": controller(),
            "count": { "kind": "integer", "value": count },
            "source": source,
        },
        {
            "kind": "moveCards",
            "cards": { "kind": "decisionResult", "decisionId": "conjuredCards1" },
            "to": { "kind": "hand", "player": controller() },
        },
    ])
}

fn run(
    engine: &mut GameEngine,
    effects: &Value,
    stack: &StackObject,
    provider: &mut dyn DecisionProvider,
) -> Result<BTreeMap<String, Value>, EngineError> {
    for effect in effects.as_array().expect("an effect list") {
        assert!(effect_supported(effect), "{effect}");
    }
    let mut decisions = BTreeMap::new();
    // Resolution snapshots target legality once, before any effect runs.
    let context = engine.target_numeric_context(stack);
    engine.with_target_numeric_context(context, |engine| {
        engine.execute_effects(
            effects,
            stack,
            &mut BTreeMap::new(),
            &mut decisions,
            provider,
        )
    })?;
    Ok(decisions)
}

#[test]
fn a_conjured_card_put_into_hand_is_a_castable_card() {
    let mut engine = test_engine(41);
    let stack = source_stack(&engine);
    let effects = conjure_into_hand(json!({ "kind": "namedCard", "name": "Conjured Spark" }), 1);
    run(&mut engine, &effects, &stack, &mut FirstOption).expect("the conjure resolves");

    let player = &engine.state.players[0];
    assert!(
        player.sideboard.is_empty(),
        "the card left the outside game"
    );
    let conjured = player
        .hand
        .iter()
        .find(|card| card.definition.name == "Conjured Spark")
        .expect("the conjured card is in its creator's hand");
    assert_eq!(conjured.owner, "player-0");
    assert!(
        !conjured.definition.is_token,
        "a conjured card is never a token"
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "cardConjured")
    );
    let conjured_id = conjured.instance_id.clone();
    let casts = engine
        .try_legal_priority_actions(0)
        .expect("priority actions are legal");
    assert!(
        casts
            .iter()
            .any(|action| action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(conjured_id.as_str())),
        "the conjured card is cast from hand like any card"
    );
}

#[test]
fn a_duplicate_keeps_copiable_values_but_no_counters_status_or_token_ness() {
    let mut engine = test_engine(43);
    let mut model = definition("Counted Model", "Creature - Elephant");
    model.is_token = true;
    let mut permanent = card_instance("player-1", &model, 0);
    permanent.instance_id = "counted-model".to_string();
    permanent.counters.insert("+1/+1".to_string(), 3);
    permanent.tapped = true;
    permanent.damage_marked = 1;
    engine.state.players[1].battlefield.push(permanent);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut stack = source_stack(&engine);
    let target = TargetRef::Permanent {
        instance_id: "counted-model".to_string(),
    };
    // Targeting captures the chosen permanent's incarnation.
    engine
        .capture_target_incarnation(&mut stack.decisions, "targetDuplicatedPermanent1", &target)
        .expect("capture the chosen permanent");
    stack
        .targets
        .insert("targetDuplicatedPermanent1".to_string(), target);
    let effects = conjure_into_hand(
        json!({
            "kind": "duplicate",
            "objects": { "kind": "chosenTargets", "id": "targetDuplicatedPermanent1" },
        }),
        1,
    );
    run(&mut engine, &effects, &stack, &mut FirstOption).expect("the duplicate resolves");

    let hand = &engine.state.players[0].hand;
    assert_eq!(hand.len(), 1, "one duplicate per object");
    let duplicate = &hand[0];
    assert_eq!(duplicate.definition.name, "Counted Model");
    assert_eq!(duplicate.definition.type_line, "Creature - Elephant");
    assert_eq!(duplicate.owner, "player-0", "the conjuring player owns it");
    assert!(duplicate.counters.is_empty(), "counters are not copiable");
    assert!(!duplicate.tapped);
    assert_eq!(duplicate.damage_marked, 0);
    assert!(!duplicate.definition.is_token, "the duplicate is a card");
    assert_eq!(
        engine.state.players[1].battlefield[0].counters.get("+1/+1"),
        Some(&3),
        "the duplicated permanent is unchanged"
    );
}

/// `seek a nonland card`: the random choice of the shared `chooseCards`.
fn seek_nonland_into_hand() -> Value {
    json!([
        {
            "kind": "chooseCards",
            "id": "chosenHiddenCards1",
            "player": controller(),
            "candidates": {
                "kind": "cards",
                "zone": { "kind": "library", "player": controller() },
                "where": { "kind": "not", "operand": { "kind": "cardTypeContains", "value": "Land" } },
            },
            "minimum": { "kind": "integer", "value": 1 },
            "maximum": { "kind": "integer", "value": 1 },
            "selection": { "kind": "random" },
        },
        {
            "kind": "moveCards",
            "cards": { "kind": "decisionResult", "decisionId": "chosenHiddenCards1" },
            "to": { "kind": "hand", "player": controller() },
        },
    ])
}

fn seek_with_library(seed: u64, nonland: usize) -> (Value, GameEngine) {
    let mut engine = test_engine(seed);
    let mut library = Vec::new();
    for index in 0..4 {
        let mut land = card_instance("player-0", &definition("Library Land", "Land"), 0);
        land.instance_id = format!("library-land-{index}");
        library.push(land);
    }
    for index in 0..nonland {
        let name = format!("Library Spell {index}");
        let mut card = card_instance("player-0", &definition(&name, "Sorcery"), 0);
        card.instance_id = format!("library-spell-{index}");
        library.push(card);
    }
    engine.state.players[0].library = library;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack = source_stack(&engine);
    let decisions = run(
        &mut engine,
        &seek_nonland_into_hand(),
        &stack,
        &mut FirstOption,
    )
    .expect("the seek resolves without asking the player");
    (decisions["chosenHiddenCards1"].clone(), engine)
}

#[test]
fn a_seek_replays_under_its_seed_and_is_a_no_op_without_a_match() {
    let (first, engine) = seek_with_library(47, 6);
    let picked = first.as_array().expect("a card list");
    assert_eq!(picked.len(), 1);
    let picked = picked[0].as_str().expect("a card id").to_string();
    assert!(picked.starts_with("library-spell-"), "only a nonland card");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == picked)
    );
    assert_eq!(engine.state.players[0].library.len(), 9);
    assert_eq!(seek_with_library(47, 6).0, first, "the same seed replays");

    // CR 609.3: no matching card in the library: nothing happens.
    let (none, engine) = seek_with_library(47, 0);
    assert_eq!(none, json!([]));
    assert!(engine.state.players[0].hand.is_empty());
    assert_eq!(engine.state.players[0].library.len(), 4);
}

fn draft_from_own_spellbook() -> Value {
    conjure_into_hand(
        json!({
            "kind": "spellbook",
            "book": { "kind": "self" },
            "selection": { "kind": "choice", "offered": 3 },
        }),
        1,
    )
}

#[test]
fn a_draft_conjures_one_offered_card_of_the_spellbook_only() {
    let mut engine = test_engine(53);
    let stack = source_stack(&engine);
    run(
        &mut engine,
        &draft_from_own_spellbook(),
        &stack,
        &mut FirstOption,
    )
    .expect("the draft resolves");
    let hand = &engine.state.players[0].hand;
    assert_eq!(hand.len(), 1);
    assert!(SPELLBOOK.contains(&hand[0].definition.name.as_str()));
    let offer = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "resolutionChoiceMade")
        .expect("the draft choice is recorded");
    let offered = offer.detail["offered"].as_array().expect("offered names");
    assert_eq!(offered.len(), 3, "a draft offers three cards");
    assert!(
        offered
            .iter()
            .all(|name| SPELLBOOK.contains(&name.as_str().unwrap_or_default()))
    );
    assert_eq!(offer.detail["selected"], json!([hand[0].definition.name]));

    // A name outside the offer is refused, even a name of the catalog.
    let mut engine = test_engine(53);
    let stack = source_stack(&engine);
    let error = run(
        &mut engine,
        &draft_from_own_spellbook(),
        &stack,
        &mut NamesOutsideTheOffer("Conjured Spark".to_string()),
    )
    .expect_err("a card outside the offer cannot be drafted");
    assert!(
        error.to_string().contains("not one of the offered"),
        "{error}"
    );
}

#[test]
fn an_absent_catalog_card_or_spellbook_is_an_explicit_error() {
    let mut engine = test_engine(59);
    let stack = source_stack(&engine);
    let unknown = conjure_into_hand(json!({ "kind": "namedCard", "name": "Midnight Clok" }), 1);
    let error = run(&mut engine, &unknown, &stack, &mut FirstOption)
        .expect_err("an unknown name is not conjured");
    assert!(
        error.to_string().contains("absent from the catalog"),
        "{error}"
    );

    let other_book = conjure_into_hand(
        json!({
            "kind": "spellbook",
            "book": { "kind": "named", "name": "Unknown Spellbook" },
            "selection": { "kind": "random" },
        }),
        1,
    );
    let error = run(&mut engine, &other_book, &stack, &mut FirstOption)
        .expect_err("an absent spellbook is not read");
    assert!(error.to_string().contains("spellbook"), "{error}");
    assert!(engine.state.players[0].hand.is_empty());
    assert!(engine.state.players[0].sideboard.is_empty());
}
