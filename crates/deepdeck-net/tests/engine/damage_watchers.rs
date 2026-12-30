//! What happens when a creature deals damage to a player (CR 510.2, 603.2): the net comes to what the Engine gives, whatever is
//! chosen, and to nothing else.

use super::lasting::{deck, idle};
use super::*;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};

const GOBLIN: Printed = ("Goblin Piker", "Creature — Goblin", "{1}{R}", "2/1", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");

/// From the blocks (none) to my second main: what I have there, by what I chose.
fn agrees(cards: &[Printed], mine: Vec<Value>, hand: &[&str], places: &[&str], expected: usize) {
    let table = Table::new(&deck(cards), &[BEARS; 24]);
    // (a land: the Engine gives no priority to a player who can do nothing)
    let mut mine = mine;
    mine.push(at("Swamp", json!({})));
    let hand: Vec<Value> = hand.iter().map(|c| json!({"definitionId": c})).collect();
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "declareBlockers", "players": [
        {"playerId": "me", "life": 20, "hand": hand, "battlefield": mine,
         "library": vec![json!({"definitionId": "Swamp"}); 15]},
        {"playerId": "opponent", "life": 20, "library": vec![json!({"definitionId": "Grizzly Bears"}); 15]},
    ]});
    let mut start = None;
    let mut engine = BTreeSet::new();
    for last in [false, true] {
        let (state, _) = table.play(&position, |state, request| {
            if request.kind != DecisionKind::Priority {
                return Some(if last { request.options.len() - 1 } else { 0 });
            }
            if request.player_id == "me" && state.stack.is_empty() {
                if start.is_none() {
                    start = Some(table.marking(state, "me"));
                }
                if state.step == GameStep::PostcombatMain {
                    return None;
                }
            }
            Some(idle(request))
        });
        assert_eq!(state.step, GameStep::PostcombatMain);
        engine.insert(held(&table.marking(&state, "me"), places));
    }
    let start = start.expect("a first priority");
    let net = outcomes(&table.net, &start, "phase:me:main2", |m| held(m, places));
    assert_eq!(net, engine);
    assert_eq!(engine.len(), expected, "{engine:?}");
}
fn attacking(name: &str, id: &str) -> Value {
    at(
        name,
        json!({"localId": id, "attacking": "opponent", "tapped": true}),
    )
}
const HAND: [&str; 4] = ["hand:me", "perms:me", "creatures:me", "life:opponent"];

const LACKEY: Printed = (
    "Goblin Lackey",
    "Creature — Goblin",
    "{R}",
    "1/1",
    "Whenever this creature deals damage to a player, you may put a Goblin permanent card from your hand onto the battlefield.",
);
#[test]
fn goblin_lackey_may_put_a_goblin() {
    let cards = [LACKEY, GOBLIN, BEARS];
    let mine = || vec![attacking(LACKEY.0, "lackey")];
    agrees(&cards, mine(), &[GOBLIN.0, BEARS.0], &HAND, 2);
    // no Goblin in hand: nothing to put
    agrees(&cards, mine(), &[BEARS.0], &HAND, 1);
}
#[test]
fn each_ninja_draws_for_each_ingenious_infiltrator() {
    let infiltrator: Printed = (
        "Ingenious Infiltrator",
        "Creature — Vedalken Ninja",
        "{2}{U}{B}",
        "2/3",
        "Ninjutsu {U}{B} ({U}{B}, Return an unblocked attacker you control to hand: Put this card onto the battlefield from your hand tapped and attacking.)\nWhenever a Ninja you control deals combat damage to a player, draw a card.",
    );
    let cards = [infiltrator, BEARS];
    let one = vec![attacking(infiltrator.0, "one"), attacking(BEARS.0, "bears")];
    agrees(&cards, one, &[], &HAND, 1);
    let two = vec![
        attacking(infiltrator.0, "one"),
        attacking(infiltrator.0, "two"),
    ];
    agrees(&cards, two, &[], &HAND, 1);
}
pub const ASCENSION: Printed = (
    "Waterbender Ascension",
    "Enchantment",
    "{1}{U}",
    "",
    "Whenever a creature you control deals combat damage to a player, put a quest counter on this enchantment. Then if it has four or more quest counters on it, draw a card.\nWaterbend {4}: Target creature can't be blocked this turn. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)",
);
#[test]
fn waterbender_ascension_draws_from_its_fourth_counter() {
    let quests = format!("pctr:me:{}:quest", ASCENSION.0);
    let places: Vec<&str> = HAND.into_iter().chain([quests.as_str()]).collect();
    for quest in [0, 2, 3, 4] {
        let mine = vec![
            attacking(BEARS.0, "bears"),
            at(ASCENSION.0, json!({"counters": {"quest": quest}})),
        ];
        agrees(&[ASCENSION, BEARS], mine, &[], &places, 1);
    }
}
