//! The loops of a deck are found in its net and played there before they count: with their needs, and what each round brings.

use crate::{Match, Printed, answer, at, compiled, nothing, read};
use deepdeck_agent_v5::deck::deck_lines::DeckLines;
use deepdeck_net::Ir;
use serde_json::{Value, json};
use std::rc::Rc;

const LENS: Printed = (
    "Sly Lens",
    "Artifact",
    "{1}",
    "",
    "When this artifact enters or leaves the battlefield, you may tap or untap target creature.",
);
const SCRAPS: Printed = (
    "Warm Scraps",
    "Artifact",
    "{1}",
    "",
    "When this artifact enters, you may discard a card. If you do, draw two cards.",
);
const PRESS: Printed = (
    "Spark Press",
    "Artifact",
    "{2}",
    "",
    "When this artifact enters, it deals 2 damage to any target.",
);
const SWAPPER: Printed = (
    "Scrap Swapper",
    "Creature — Goblin Artificer",
    "{R}",
    "1/1",
    "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
);
const SINKER: Printed = (
    "Scrap Sinker",
    "Creature — Goblin Artificer",
    "{1}{R}",
    "1/1",
    "When this creature enters, you may search your library for an artifact card, put it into your graveyard, then shuffle.",
);
const WALL: Printed = ("Plain Wall", "Creature — Wall", "{2}", "0/7", "Defender");
const OGRE: Printed = ("Plain Ogre", "Creature — Ogre", "{1}{R}", "3/3", "");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

fn lines(cards: &[Printed]) -> Rc<DeckLines> {
    let deck: Vec<Ir> = cards
        .iter()
        .flat_map(|card| vec![read(&compiled(*card)).with("section", "main"); 4])
        .collect();
    DeckLines::of_deck(&deck, 100, 60.0, &|| 0.0)
}

fn sorted(cards: impl IntoIterator<Item = deepdeck_net::Sym>) -> Vec<String> {
    let mut out: Vec<String> = cards.into_iter().map(|card| card.to_string()).collect();
    out.sort();
    out
}

#[test]
fn a_loop_that_wins_is_a_line_of_the_deck_with_its_needs() {
    let found = lines(&[OGRE, SINKER, LENS, PRESS, SWAPPER, MOUNTAIN]);
    let told = format!("{:?} {:?}", found.loops, found.sought);
    let pieces = ["Scrap Swapper", "Sly Lens", "Spark Press"];
    let wins = found.loops.iter().find(|l| l.gain.push.life > 0.0);
    assert_eq!(sorted(wins.expect(&told).cards()), pieces, "{told}");
    let line = found.lines.iter().find(|line| line.family == *"loop");
    let line = line.expect(&told);
    assert_eq!(sorted(line.goal.iter().copied()), pieces);
    let sinks = line.needs.iter().flat_map(|need| &need.ways);
    let sinks = sinks.filter(|way| way.card == *"Scrap Sinker").count();
    assert!(sinks > 0, "{line:?}");
    assert_eq!((found.sought.left, found.sought.cut), (0, 0), "{told}");
    // what wins is played first, and no cards that give nothing back are played
    let sets: Vec<String> = (found.sought.sets.iter().map(|set| set.json(false))).collect();
    let first = sets.first().expect(&told);
    assert!(pieces.iter().all(|card| first.contains(card)), "{sets:?}");
    let swaps = sets.iter().all(|set| set.contains("Scrap Swapper"));
    assert!(swaps, "{sets:?}");
}

#[test]
fn a_loop_that_draws_tells_which_card_it_wins_with() {
    let found = lines(&[LENS, PRESS, SCRAPS, SWAPPER, MOUNTAIN]);
    let told = format!("{:?}", found.loops);
    let draws = found.loops.iter().find(|l| {
        l.gain.draws > 0.0 && sorted(l.cards()) == ["Scrap Swapper", "Sly Lens", "Warm Scraps"]
    });
    let draws = draws.expect(&told);
    assert_eq!(sorted(draws.finds.iter().copied()), ["Spark Press"]);
    assert!(draws.chance > 0.9, "{told}");
}

#[test]
fn without_what_untaps_the_source_there_is_no_loop() {
    let found = lines(&[OGRE, PRESS, SCRAPS, SWAPPER, MOUNTAIN]);
    assert!(found.loops.is_empty(), "{:?}", found.loops);
}

/// A piece is missing: what puts it where the loop needs it is played before a better body of the same cost.
#[test]
fn the_card_that_finds_the_missing_piece_comes_first() {
    let cards = Match::new(
        &[OGRE, SINKER, LENS, PRESS, SWAPPER, MOUNTAIN],
        &[WALL, MOUNTAIN],
    );
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1,
             "library": named(&["Mountain", "Spark Press", "Mountain", "Mountain"]),
             "hand": named(&["Plain Ogre", "Scrap Sinker"]),
             "battlefield": named(&["Scrap Swapper", "Sly Lens", "Mountain", "Mountain"])},
            {"playerId": "opponent", "life": 20, "battlefield": named(&["Plain Wall"]), "library": vec![at("Mountain", json!({})); 12]},
        ],
    });
    let agent = cards.agent();
    let mut played = vec![];
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        let label = request.options[taken].label.clone();
        let why = agent.last_decision_explanation().json(false);
        let cast = label.contains("Ogre") || label.contains("Sinker");
        played.push(format!("{label} [{why}]"));
        (!cast).then_some(taken)
    });
    assert!(
        played
            .last()
            .is_some_and(|l| l.starts_with("Cast Scrap Sinker")),
        "{played:?}"
    );
}

/// Each time round leaves one creature more and wins nothing: it is one move, as many times as it is worth.
#[test]
fn a_loop_that_only_makes_creatures_is_played_many_times() {
    const CALLER: Printed = (
        "Herd Caller",
        "Creature — Elf",
        "{1}{G}",
        "1/1",
        "Whenever another creature enters the battlefield under your control, untap this creature.\n{T}: Create a 1/1 green Saproling creature token.",
    );
    let cards = Match::new(&[CALLER, MOUNTAIN], &[MOUNTAIN]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1, "battlefield": [at("Herd Caller", json!({}))],
             "library": vec![at("Mountain", json!({})); 12]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Mountain", json!({})); 12]},
        ],
    });
    let agent = cards.agent();
    let (mut made, mut said) = (0, vec![]);
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        let label = request.options[taken].label.clone();
        made += usize::from(label.contains("Activate"));
        said.push(format!(
            "{label} [{}]",
            agent.last_decision_explanation().get("reason").py_str()
        ));
        (made < 5 && said.len() < 40).then_some(taken)
    });
    assert_eq!(made, 5, "{said:#?} {:#?}", agent.value_counters.borrow());
    assert!(
        said.iter().any(|said| said.contains("times round")),
        "{said:#?}"
    );
}
