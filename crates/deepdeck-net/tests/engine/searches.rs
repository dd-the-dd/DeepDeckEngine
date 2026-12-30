//! A spell that searches a library for a card its X allows: the cards the Engine offers, and those the net's cast takes.

use super::*;
use deepdeck_engine_runtime::engine::DecisionChoice;

const ZENITH: Printed = (
    "Green Sun's Zenith",
    "Sorcery",
    "{X}{G}",
    "",
    "Search your library for a green creature card with mana value X or less, put it onto the battlefield, then shuffle. Shuffle Green Sun's Zenith into its owner's library.",
);
const DECK: [Printed; 5] = [
    ("Llanowar Elves", "Creature — Elf Druid", "{G}", "1/1", ""),
    ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", ""),
    (
        "Colossal Dreadmaw",
        "Creature — Dinosaur",
        "{4}{G}{G}",
        "6/6",
        "Trample",
    ),
    ("Gray Ogre", "Creature — Ogre", "{2}{R}", "2/2", ""),
    ("Forest", "Basic Land — Forest", "", "", ""),
];

/// The cards the Engine lets me find with this X.
fn found(state: &GameState, request: &EngineDecisionRequest) -> BTreeSet<String> {
    let Some(DecisionChoice::CardSelection {
        candidate_card_instance_ids: ids,
        ..
    }) = &request.choice
    else {
        return BTreeSet::new();
    };
    let library = state.players[0].library.iter();
    library
        .filter(|card| ids.contains(&card.instance_id))
        .map(|card| card.definition.name.clone())
        .collect()
}

#[test]
fn a_search_takes_a_card_its_x_allows() {
    let deck: Vec<Printed> = [ZENITH].into_iter().chain(DECK).collect();
    let table = Table::new(&deck, &deck);
    let library: Vec<Value> = DECK.iter().map(|c| json!({"definitionId": c.0})).collect();
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": vec!["G"; 8], "library": library,
         "hand": [{"definitionId": "Green Sun's Zenith"}]},
        {"playerId": "opponent", "life": 20, "library": library}]});
    let (start, _) = table.play(&position, |_, _| None);
    let marking = table.marking(&start, "me");
    let casts: Vec<_> = table
        .net
        .enabled_transitions(&marking)
        .into_iter()
        .filter(|t| t.is("cast") && t.card == Some("Green Sun's Zenith".into()))
        .collect();
    for (x, cards) in [(0, 0), (1, 1), (2, 2), (5, 2), (6, 3)] {
        let mut cast = false;
        let (state, request) = table.play(&position, |state, request| {
            if !cast {
                cast = true;
                let asked = |o: &LegalAction| {
                    o.kind == ActionKind::CastSpell && o.decisions.get("xValue") == Some(&json!(x))
                };
                return Some(request.options.iter().position(asked).expect("this X"));
            }
            if request.choice.is_some() || state.stack.is_empty() {
                return None;
            }
            let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
            request.options.iter().position(pass)
        });
        let engine = found(&state, &request);
        let net: BTreeSet<String> = casts
            .iter()
            .filter(|t| t.told("x").py_str() == x.to_string())
            .filter_map(|t| Some(t.told("picks").sym()?.to_string()))
            .collect();
        assert_eq!(net, engine, "X = {x}");
        assert_eq!(net.len(), cards, "X = {x}");
    }
}
