//! `Spells and abilities your opponents control can't cause their controller
//! to search their library` (CR 101.2, 701.23) against real search programs:
//! the spell's controller, the searcher and the library are independent.
use super::*;

const PROHIBITION: &str = "Spells and abilities your opponents control can't cause their controller to search their library.";
const OWN_SEARCH: &str =
    "Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.";
const OPPONENT_LIBRARY: &str =
    "Search target opponent's library for a card and exile that card. Then that player shuffles.";

struct TakeFirstCard;

impl DecisionProvider for TakeFirstCard {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
    fn choose_card_instance_ids(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        match request.choice.as_ref() {
            Some(DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                ..
            }) => Ok(candidate_card_instance_ids
                .iter()
                .take(1)
                .cloned()
                .collect()),
            _ => Ok(Vec::new()),
        }
    }
}

fn rule(type_line: &str, text: &str) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Quiet Archive".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("one rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

/// Player 0 controls the prohibition; `caster` resolves `text`.
fn cast(caster: &str, text: &str, target: Option<&str>) -> GameEngine {
    let mut engine = test_engine(2);
    let mut archive = test_instance(
        "archive",
        test_definition("archive", "Enchantment"),
        "player-0",
    );
    archive.definition.rules = vec![rule("Enchantment", PROHIBITION)];
    engine.state.players[0].battlefield = vec![archive];
    let spell = rule("Sorcery", text);
    let targets = target
        .map(|player_id| {
            (
                spell["declaration"]["decisions"][0]["id"]
                    .as_str()
                    .expect("a declared player")
                    .to_string(),
                TargetRef::Player {
                    player_id: player_id.to_string(),
                },
            )
        })
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let object = StackObject {
        id: "stack:search".to_string(),
        controller: caster.to_string(),
        card: test_instance("search", test_definition("search", "Sorcery"), caster),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(spell.clone()),
        decisions: BTreeMap::new(),
        targets,
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &spell["effects"],
        &object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut TakeFirstCard,
    )
    .expect("the search program resolves");
    engine
}

fn recorded(engine: &GameEngine, kind: &str) -> bool {
    engine.state.events.iter().any(|event| event.kind == kind)
}

#[test]
fn an_opponents_spell_cannot_make_them_search_their_library() {
    let engine = cast("player-1", OWN_SEARCH, None);
    assert!(engine.state.players[1].battlefield.is_empty());
    assert!(recorded(&engine, "librarySearchProhibited"));
    assert!(
        recorded(&engine, "zoneShuffled"),
        "the rest of the program still happens"
    );
}

#[test]
fn its_controllers_own_search_is_ordinary() {
    let engine = cast("player-0", OWN_SEARCH, None);
    assert_eq!(engine.state.players[0].battlefield.len(), 2);
    assert!(!recorded(&engine, "librarySearchProhibited"));
}

#[test]
fn an_opponent_may_search_another_players_library() {
    let engine = cast("player-1", OPPONENT_LIBRARY, Some("player-0"));
    assert_eq!(engine.state.players[0].exile.len(), 1);
    assert!(!recorded(&engine, "librarySearchProhibited"));
}
