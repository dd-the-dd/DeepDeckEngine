//! Between two games: the main deck v5 answers with, from the opponent's cards it has seen alone.

use crate::{Match, Printed, compiled, read};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_net::{Ir, Map, Sym, ir};

const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const SNAIL: Printed = ("Snail", "Creature — Snail", "{1}{G}", "0/1", "");
const GIANT: Printed = ("Giant", "Creature — Giant", "{1}{G}", "6/6", "");
const ANGEL: Printed = ("Angel", "Creature — Angel", "{9}{W}", "9/9", "");

/// The list of the match, as the Engine gives it: an entry a copy.
fn list(cards: &[(Printed, usize, bool)]) -> Vec<Ir> {
    let copies = cards.iter().flat_map(|(card, n, side)| {
        let card = read(&compiled(*card)).with("isSideboard", *side);
        vec![card; *n]
    });
    copies.collect()
}

fn ids(deck: &[Ir], which: impl Fn(&Ir) -> bool) -> Vec<Sym> {
    let named = deck.iter().enumerate().filter(|(_, card)| which(card));
    named
        .map(|(i, card)| Sym::from(format!("me:{}:{i}", card.get("id").py_str())))
        .collect()
}

/// The question between two games, the opponent's cards of the last one in its graveyard.
fn question(deck: &[Ir], seen: &[Printed]) -> Decision {
    let every = ids(deck, |_| true);
    let main = ids(deck, |card| !card.get("isSideboard").truthy());
    let nothing = || Ir::list(Vec::<Ir>::new());
    let shown: Vec<Ir> = seen
        .iter()
        .enumerate()
        .map(|(i, card)| ir!({"instanceId": format!("theirs:{i}"), "owner": "them", "controller": "them", "definition": read(&compiled(*card))}))
        .collect();
    let player = |id: &str, graveyard: Ir| {
        ir!({"id": id, "life": 20_i64, "hand": nothing(), "library": nothing(), "battlefield": nothing(), "graveyard": graveyard,
             "exile": nothing(), "commandZone": nothing()})
    };
    let seats = vec![player("me", nothing()), player("them", Ir::list(shown))];
    let state = ir!({"turnNumber": 9_i64, "activePlayer": 0_i64, "step": "end", "stack": nothing(), "players": Ir::list(seats),
                     "outcome": ir!({"winner": "them"})});
    let raw = ir!({"id": "sideboard:1:me:configure", "kind": "sideboarding", "playerId": "me",
        "choice": ir!({"kind": "cardSelection", "decisionId": "sideboard:1:me:configure:cards", "candidateCardInstanceIds": Ir::list(every),
                       "minimum": 60_i64, "maximum": deck.len() as i64}),
        "options": Ir::list(vec![ir!({"id": "sideboard:1:me:configure:confirm", "kind": "chooseResolution",
                                      "decisions": ir!({"initialMainDeckIds": Ir::list(main)})})])});
    Decision::new(
        Sym::new("sideboard:1:me:configure"),
        Sym::new("me"),
        raw,
        state,
        None,
    )
}

/// The names of the main deck it answers with, and what it says of it.
fn chosen(agent: &TreeAgent, deck: &[Ir], decision: &Decision) -> (Map<String, usize>, Ir) {
    let answer = agent.make_decision(decision);
    let mut out: Map<String, usize> = Map::default();
    for id in answer.get("cardInstanceIds").items() {
        let id = id.py_str();
        let at: usize = id
            .rsplit(':')
            .next()
            .and_then(|n| n.parse().ok())
            .expect("a place");
        *out.entry(deck[at].get("name").py_str()).or_insert(0) += 1;
    }
    let told = agent.explanation.borrow().clone().expect("it is told");
    (out, told)
}

fn agent(deck: &[Ir]) -> TreeAgent {
    let agent = Match::new(&[FOREST, BEAR], &[FOREST]).agent();
    agent.game_starts(&Ir::empty(), Sym::new("me"), deck);
    agent
}

#[test]
fn a_better_creature_comes_in_and_the_deck_keeps_its_size() {
    let deck = list(&[
        (FOREST, 26, false),
        (BEAR, 18, false),
        (SNAIL, 16, false),
        (GIANT, 4, true),
        (ANGEL, 2, true),
    ]);
    let agent = agent(&deck);
    let (main, told) = chosen(&agent, &deck, &question(&deck, &[FOREST, FOREST, BEAR]));
    let of = |name: &str| main.get(name).copied().unwrap_or(0);
    assert!(of("Giant") >= 1, "{told:?}");
    assert_eq!(of("Giant") + of("Snail") + of("Bear"), 34, "{told:?}");
    assert_eq!((of("Forest"), of("Angel")), (26, 0), "{told:?}");
    // (the next game is played with that deck)
    let held = agent.planner.my_deck();
    let giants = held.iter().filter(|c| c.get("name").py_str() == "Giant");
    assert_eq!((held.len(), giants.count()), (60, of("Giant")));
}

/// The opponent's list is given to the agent, but not to the choice of a sideboard.
#[test]
fn only_the_cards_seen_are_read() {
    let deck = list(&[(FOREST, 26, false), (SNAIL, 34, false), (GIANT, 4, true)]);
    let given = agent(&deck);
    let theirs = [("them", list(&[(FOREST, 20, false), (GIANT, 40, false)]))];
    let theirs = theirs
        .into_iter()
        .map(|(id, cards)| (Sym::new(id), cards))
        .collect();
    given.face(&theirs, vec![], false);
    let asked = question(&deck, &[FOREST, FOREST, BEAR]);
    let (main, told) = chosen(&given, &deck, &asked);
    let (same, said) = chosen(&agent(&deck), &deck, &asked);
    assert_eq!(main, same, "{told:?} {said:?}");
    // (nothing seen: nothing to choose from, and the deck stands)
    let (main, told) = chosen(&agent(&deck), &deck, &question(&deck, &[]));
    assert_eq!((main["Snail"], main.get("Giant")), (34, None), "{told:?}");
}
