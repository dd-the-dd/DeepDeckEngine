//! "You may sacrifice a creature. When you do, ...": the net makes it in two moves, and the agent answers the Engine for the
//! whole ability of the printed card: whether a creature goes and which one, then what is destroyed.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_engine_runtime::engine::ActionKind;
use serde_json::{Value, json};

const GRIST: Printed = (
    "Grist, the Hunger Tide",
    "Legendary Planeswalker — Grist",
    "{1}{B}{G}",
    "3",
    "As long as Grist isn't on the battlefield, it's a 1/1 Insect creature in addition to its other types.\n+1: Create a 1/1 black and green Insect creature token, then mill a card. If an Insect card was milled this way, put a loyalty counter on Grist and repeat this process.\n−2: You may sacrifice a creature. When you do, destroy target creature or planeswalker.\n−5: Each opponent loses life equal to the number of creature cards in your graveyard.",
);
const RAT: Printed = ("Rat", "Creature — Rat", "{B}", "1/1", "");
const ELK: Printed = ("Elk", "Creature — Elk", "{3}{G}", "5/5", "");
const WALL: Printed = ("Wall", "Creature — Wall", "{1}{G}", "0/2", "");
const GIANT: Printed = ("Giant", "Creature — Giant", "{6}{G}", "9/9", "Trample");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// What my turn leaves.
struct Left {
    mine: Vec<String>,
    theirs: Vec<String>,
    loyalty: Option<i32>,
    /// The loyalty abilities I activated.
    used: Vec<i64>,
    /// What the agent answered.
    said: Vec<String>,
}

/// My turn with Grist at three loyalty and these creatures against those, at two life. The agent answers all I am asked;
/// `sent`: but the first ability is its −2, whatever the agent thinks of it.
fn turn(mine: &[&str], theirs: &[&str], sent: bool) -> Left {
    let cards = Match::new(&[GRIST, RAT, ELK, SWAMP], &[GIANT, WALL, SWAMP]);
    let mut there = named(mine);
    there.push(at(GRIST.0, json!({"counters": {"loyalty": 3}})));
    let there = json!({
    "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 2, "battlefield": there, "library": named(&["Swamp"; 12])},
        {"playerId": "opponent", "life": 20, "battlefield": named(theirs), "library": named(&["Swamp"; 12])},
    ]});
    let agent = cards.agent();
    let (mut used, mut said, mut left) = (vec![], vec![], None);
    cards.play_turns(&there, 2, |state, request| {
        agent.remember_stack(&asked(state, request));
        if state.active_player != 0 {
            let names = |player: usize| -> Vec<String> {
                let cards = &state.players[player].battlefield;
                cards.iter().map(|c| c.definition.name.clone()).collect()
            };
            let mut walkers = state.players[0].battlefield.iter();
            let grist = walkers.find(|c| c.definition.name == GRIST.0);
            let loyalty = grist.and_then(|c| c.counters.get("loyalty"));
            left = Some((names(0), names(1), loyalty.map(|n| *n as i32)));
            return None;
        }
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let change = |at: usize| {
            let option = &request.options[at];
            let change = option.decisions.get("loyaltyChange")?.as_i64();
            change.filter(|_| option.kind == ActionKind::ActivateAbility)
        };
        let two = (0..request.options.len()).find(|at| change(*at) == Some(-2));
        let taken = match two.filter(|_| sent && used.is_empty()) {
            Some(at) => at,
            None => {
                let at = answer(&agent, state, request);
                said.push(format!("{}: {}", request.id, request.options[at].label));
                at
            }
        };
        used.extend(change(taken));
        Some(taken)
    });
    let (mine, theirs, loyalty) = left.unwrap_or_else(|| panic!("no turn after mine: {said:#?}"));
    Left {
        mine,
        theirs,
        loyalty,
        used,
        said,
    }
}

impl Left {
    fn why(&self) -> String {
        format!(
            "{:?} against {:?}, loyalty {:?}, used {:?}: {:#?}",
            self.mine, self.theirs, self.loyalty, self.used, self.said
        )
    }
}

fn holds(cards: &[String], card: &str) -> bool {
    cards.iter().any(|c| c == card)
}

/// The Giant wins next turn: only the −2 stops it, at the price of the Rat. The agent chooses all of it.
#[test]
fn a_creature_is_given_up_then_the_right_one_destroyed() {
    let left = turn(&["Rat", "Elk"], &["Giant", "Wall"], false);
    let why = left.why();
    assert_eq!(left.used, [-2], "{why}");
    assert_eq!(left.loyalty, Some(1), "{why}");
    assert!(!holds(&left.theirs, "Giant"), "{why}");
    assert!(holds(&left.theirs, "Wall"), "{why}");
    assert!(!holds(&left.mine, "Rat"), "{why}");
    assert!(holds(&left.mine, "Elk"), "{why}");
}

/// With no creature to sacrifice, the ability costs its loyalty and nothing dies.
#[test]
fn nothing_to_sacrifice_destroys_nothing() {
    let left = turn(&[], &["Wall"], true);
    let why = left.why();
    assert_eq!(left.used, [-2], "{why}");
    assert_eq!(left.loyalty, Some(1), "{why}");
    assert!(holds(&left.theirs, "Wall"), "{why}");
}

/// "You may": with nobody across to destroy, the Elk would go for Grist itself or for nothing. The agent declines.
#[test]
fn a_sacrifice_that_brings_nothing_is_declined() {
    let left = turn(&["Elk"], &[], true);
    let why = left.why();
    assert_eq!(left.used, [-2], "{why}");
    assert_eq!(left.loyalty, Some(1), "{why}");
    assert!(holds(&left.mine, "Elk"), "{why}");
}
