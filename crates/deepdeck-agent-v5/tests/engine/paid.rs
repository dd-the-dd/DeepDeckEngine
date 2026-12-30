//! A line of the deck counts from the turn it can be paid for, with the net's own costs, mana and taxes.

use crate::{COPIES, Match, Printed, asked, at, read};
use deepdeck_agent_v5::deck::deck_lines::{DeckLines, MAX_LINES, Potential, SEARCH_SECONDS};
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_net::Ir;
use serde_json::{Value, json};
use std::rc::Rc;

pub const DEPTHS: Printed = (
    "Dark Depths",
    "Legendary Snow Land",
    "",
    "",
    "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
);
pub const STAGE: Printed = (
    "Thespian's Stage",
    "Land",
    "",
    "",
    "{T}: Add {C}.\n{2}, {T}: This land becomes a copy of target land, except it has this ability.",
);
pub const TOMB: Printed = (
    "Ancient Tomb",
    "Land",
    "",
    "",
    "{T}: Add {C}{C}. This land deals 2 damage to you.",
);
pub const SPHERE: Printed = (
    "Sphere of Resistance",
    "Artifact",
    "{2}",
    "",
    "Spells cost {1} more to cast.",
);
const DAMPING: Printed = (
    "Damping Sphere",
    "Artifact",
    "{2}",
    "",
    "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.\nEach spell a player casts costs {1} more to cast for each other spell that player has cast this turn.",
);
pub const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
pub const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const FREE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
const PETAL: Printed = (
    "Lotus Petal",
    "Artifact",
    "{0}",
    "",
    "{T}, Sacrifice this artifact: Add one mana of any color.",
);
const ENTOMB: Printed = (
    "Entomb",
    "Instant",
    "{B}",
    "",
    "Search your library for a card, put that card into your graveyard, then shuffle.",
);
const KIKI: Printed = (
    "Kiki-Jiki, Mirror Breaker",
    "Legendary Creature — Goblin Shaman",
    "{2}{R}{R}{R}",
    "2/2",
    "Haste\n{T}: Create a token that's a copy of target nonlegendary creature you control, except it has haste. Sacrifice it at the beginning of the next end step.",
);
const EXARCH: Printed = (
    "Deceiver Exarch",
    "Creature — Phyrexian Cleric",
    "{2}{U}",
    "1/4",
    "Flash\nWhen this creature enters, choose one —\n• Untap target permanent you control.\n• Tap target permanent an opponent controls.",
);
const REANIMATE: Printed = (
    "Reanimate",
    "Sorcery",
    "{B}",
    "",
    "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
);
const WURM: Printed = (
    "Yargle, Glutton of Urborg",
    "Legendary Creature — Frog Spirit",
    "{4}{B}",
    "9/3",
    "",
);

fn row(cards: &[&str]) -> Vec<Value> {
    cards.iter().map(|name| at(name, json!({}))).collect()
}

/// P(assembled by turn t) of my first line of this family (and with this card), at a position of mine.
fn odds(cards: &Match, family: &str, card: &str, mine: Value) -> Vec<f64> {
    let deck: Vec<Ir> = read(&cards.decks[0])
        .items()
        .iter()
        .map(|c| c.with("quantity", COPIES as i64).with("section", "main"))
        .collect();
    let lines = DeckLines::of_deck(&deck, MAX_LINES, SEARCH_SECONDS, &|| 0.0);
    let net = cards.net();
    let player = "me".into();
    let potential = Potential::new(
        net.clone(),
        Some(lines.clone()),
        player,
        0.5,
        true,
        true,
        true,
    );
    let mut me = json!({"playerId": "me", "life": 20});
    let more = mine.as_object().expect("a player").clone();
    me.as_object_mut().expect("a player").extend(more);
    let there = json!({
        "turnNumber": 7, "activePlayerId": "me", "step": "precombatMain",
        "players": [me, {"playerId": "opponent", "life": 20, "library": row(&["Island"; 10])}],
    });
    let mut found = None;
    cards.play(&there, |state, request| {
        let raw = asked(state, request).game.raw.clone();
        let marking = observed_marking(&net, &raw, "me", None);
        let line = lines
            .lines
            .iter()
            .position(|line| line.family == *family && line.goal.iter().any(|goal| *goal == *card));
        let line = line.unwrap_or_else(|| {
            let known = lines.lines.iter().map(|l| (l.family, &l.goal));
            panic!("no such line: {:?}", known.collect::<Vec<_>>())
        });
        let odds: Rc<[f64]> = lines.assembled(line, &potential.seen(&marking));
        found = Some(odds.to_vec());
        None
    });
    found.expect("a decision")
}

/// The Stage's activation asks for {2} and the Stage's own tap: two more mana, whatever a Sphere asks of the spells.
#[test]
fn the_copy_counts_once_two_other_lands_pay_for_it() {
    let cards = Match::new(
        &[DEPTHS, STAGE, TOMB, FOREST, GIANT, SPHERE, DAMPING, FREE],
        &[ISLAND],
    );
    let with = |more: &[&str], library: &str| {
        let there = [&["Dark Depths", "Thespian's Stage"][..], more].concat();
        // (a card that may be played, so that there is a decision to read)
        let mine = json!({"battlefield": row(&there), "hand": row(&["Memnite"]), "library": row(&[library; 15])});
        odds(&cards, "copy", "Dark Depths", mine)
    };
    for taxed in [&[][..], &["Sphere of Resistance"]] {
        let of = |lands: &[&str], library| with(&[lands, taxed].concat(), library);
        assert_eq!(of(&["Forest"], "Hill Giant"), [0.0; 4], "one land");
        assert_eq!(of(&["Forest"; 2], "Hill Giant"), [1.0; 4], "two lands");
        assert_eq!(of(&["Forest"; 3], "Hill Giant"), [1.0; 4], "three lands");
        // the land drawn next turn is the second one
        assert_eq!(of(&["Forest"], "Forest"), [0.0, 1.0, 1.0, 1.0]);
    }
    assert_eq!(with(&["Ancient Tomb"], "Hill Giant"), [1.0; 4]);
    let damped = with(&["Ancient Tomb", "Damping Sphere"], "Hill Giant");
    assert_eq!(damped, [0.0; 4], "the Tomb makes one mana");
}

/// Lands tapped now pay for it next turn, and so does a Stage that is tapped.
#[test]
fn what_is_tapped_now_counts_next_turn() {
    let cards = Match::new(&[DEPTHS, STAGE, FOREST, GIANT, FREE], &[ISLAND]);
    let with = |stage: Value, forest: Value| {
        let there = [
            at("Dark Depths", json!({})),
            at("Thespian's Stage", stage),
            at("Forest", forest.clone()),
            at("Forest", forest),
        ];
        let mine = json!({"battlefield": there, "hand": row(&["Memnite"]), "library": row(&["Hill Giant"; 20])});
        odds(&cards, "copy", "Dark Depths", mine)
    };
    let (up, tapped) = (json!({}), json!({"tapped": true}));
    assert_eq!(with(up.clone(), up.clone()), [1.0; 4]);
    assert_eq!(with(up.clone(), tapped.clone()), [0.0, 1.0, 1.0, 1.0]);
    assert_eq!(with(tapped, up), [0.0, 1.0, 1.0, 1.0]);
}

/// One land a turn: with both pieces in hand and one land there, the second piece comes on the second turn and leaves one
/// mana; a third land pays for the copy on the third.
#[test]
fn each_piece_takes_the_land_drop_of_a_turn() {
    let cards = Match::new(&[DEPTHS, STAGE, FOREST, GIANT, FREE], &[ISLAND]);
    let with = |there: &[&str], hand: &[&str]| {
        let mine = json!({"battlefield": row(there), "hand": row(hand), "library": row(&["Hill Giant"; 20])});
        odds(&cards, "copy", "Dark Depths", mine)
    };
    let pieces = ["Dark Depths", "Thespian's Stage"];
    assert_eq!(with(&["Forest"; 2], &pieces), [0.0, 0.0, 1.0, 1.0]);
    let more = [&pieces[..], &["Forest"]].concat();
    assert_eq!(with(&["Forest"], &more), [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(with(&["Forest"], &pieces), [0.0; 4]);
}

/// {B} is not paid by a Forest.
#[test]
fn the_colours_have_to_be_there() {
    let cards = Match::new(
        &[
            REANIMATE, ENTOMB, WURM, FREE, PETAL, FOREST, SWAMP, GIANT, SPHERE,
        ],
        &[ISLAND],
    );
    let holding = |there: &[&str], more: &str| {
        let mine = json!({
            "battlefield": row(there), "hand": row(&["Reanimate", "Memnite", more]), "library": row(&["Hill Giant"; 20]),
            "graveyard": row(&["Yargle, Glutton of Urborg"]),
        });
        odds(&cards, "reanimation", "Yargle, Glutton of Urborg", mine)
    };
    let with = |there: &[&str]| holding(there, "Memnite");
    assert_eq!(with(&["Swamp"]), [0.0, 1.0, 1.0, 1.0]);
    assert_eq!(with(&["Forest"; 3]), [0.0; 4]);
    // the spell costs one more
    assert_eq!(with(&["Swamp", "Sphere of Resistance"]), [0.0; 4]);
    assert_eq!(
        with(&["Swamp", "Forest", "Sphere of Resistance"]),
        [0.0, 1.0, 1.0, 1.0]
    );
    // a Petal makes it, but not once it costs the Forest's mana itself
    assert_eq!(holding(&["Forest"], "Lotus Petal"), [0.0, 1.0, 1.0, 1.0]);
    let taxed = ["Forest", "Sphere of Resistance"];
    assert_eq!(holding(&taxed, "Lotus Petal"), [0.0; 4]);
}

/// Nothing is left to pay for: assembled now, with no mana at all.
#[test]
fn a_line_with_nothing_left_to_pay_counts_at_once() {
    let cards = Match::new(&[KIKI, EXARCH, FREE, ISLAND], &[ISLAND]);
    let there = row(&["Kiki-Jiki, Mirror Breaker", "Deceiver Exarch"]);
    let mine =
        json!({"battlefield": there, "hand": row(&["Memnite"]), "library": row(&["Island"; 20])});
    assert_eq!(odds(&cards, "loop", "Deceiver Exarch", mine), [1.0; 4]);
}
