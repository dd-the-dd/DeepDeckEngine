//! A trigger on the stack that acts on the player who set it off (CR 603.2): the other player's is not read as its
//! controller's own, and one that does not name the player is counted.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::agent::stack::{player_unread, read_stack, ways};
use deepdeck_agent_v5::search::turn_tree::TurnTree;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::{Ir, Marking, Sym};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const STIFLE: Printed = (
    "Stifle",
    "Instant",
    "{U}",
    "",
    "Counter target activated or triggered ability. (Mana abilities can't be targeted.)",
);
const TABLET: Printed = (
    "Copper Tablet",
    "Artifact",
    "{2}",
    "",
    "At the beginning of each player's upkeep, Copper Tablet deals 1 damage to that player.",
);
const PILLAR: Printed = (
    "Pyrostatic Pillar",
    "Enchantment",
    "{1}{R}",
    "",
    "Whenever a player casts a spell with mana value 3 or less, Pyrostatic Pillar deals 2 damage to that player.",
);
const ARENA: Printed = (
    "Phyrexian Arena",
    "Enchantment",
    "{1}{B}{B}",
    "",
    "At the beginning of your upkeep, you draw a card and you lose 1 life.",
);
const PLAYERS: [&str; 2] = ["me", "opponent"];

fn cards() -> Match {
    let deck = [ISLAND, FOREST, BEARS, STIFLE, TABLET, PILLAR, ARENA];
    Match::new(&deck, &deck)
}

fn other(player: &str) -> &'static str {
    if player == "me" { "opponent" } else { "me" }
}

/// `card` in play under `controller`, about to be set off by `by`: by the Bears they cast, or by their next upkeep. I hold a
/// Stifle, and have `life` life.
fn position(card: &str, controller: &str, by: &str, life: i64) -> Value {
    let casts = card == PILLAR.0;
    let library = vec![json!({"definitionId": "Island"}); 8];
    let players = PLAYERS.map(|player| {
        let mut field = vec![at("Island", json!({}))];
        let mut hand = vec![];
        if player == controller {
            field.push(at(card, json!({})));
        }
        if player == "me" {
            hand.push(json!({"definitionId": "Stifle"}));
        }
        if casts && player == by {
            field.extend([at("Forest", json!({})), at("Forest", json!({}))]);
            hand.push(json!({"definitionId": "Grizzly Bears"}));
        }
        let life = if player == "me" { life } else { 20 };
        json!({"playerId": player, "life": life, "library": library, "hand": hand, "battlefield": field})
    });
    let active = if casts { by } else { other(by) };
    json!({"turnNumber": 4, "activePlayerId": active, "step": "precombatMain", "players": players})
}

/// Plays it: `look` sees my first priority with the trigger on the stack. What it cost each player once it has resolved.
fn played(
    cards: &Match,
    position: &Value,
    mut look: impl FnMut(&GameState, &EngineDecisionRequest),
) -> [f64; 2] {
    let lives = |state: &GameState| {
        PLAYERS.map(|id| {
            let player = state.players.iter().find(|p| p.id == id);
            f64::from(player.expect("a player").life)
        })
    };
    let (mut cast, mut before, mut after) = (false, None, None);
    cards.play_turns(position, 2, |state, request| {
        let waits = state.stack.iter().any(|o| o.ability_kind.is_some());
        if before.is_some() && !waits {
            after = Some(lives(state));
            return None;
        }
        if request.kind != DecisionKind::Priority {
            return Some(0);
        }
        if waits && before.is_none() && request.player_id == "me" {
            before = Some(lives(state));
            look(state, request);
        }
        let bears = request.options.iter().position(|o| {
            o.label.contains("Grizzly Bears") && !o.label.to_lowercase().starts_with("pass")
        });
        if let Some(bears) = bears.filter(|_| !cast) {
            cast = true;
            return Some(bears);
        }
        Some(nothing(request))
    });
    let before = before.expect("the trigger was on the stack at a priority of mine");
    let after = after.expect("the trigger resolved");
    [before[0] - after[0], before[1] - after[1]]
}

/// The tree, what it reads of the position, and the trigger's object on the stack.
fn read(
    cards: &Match,
    state: &GameState,
    request: &EngineDecisionRequest,
) -> (Rc<TurnTree>, Rc<Marking>, Ir) {
    let (net, agent) = (cards.net(), cards.agent());
    let decision = asked(state, request);
    let marking = Rc::new(agent.planner.marking(&net, &decision));
    let seat = agent.planner.tables(&net);
    let share = Rc::new(WinShare::new(seat, None, Rc::new(|| 0.0)));
    let tree = TurnTree::new(&share, &[], &[]);
    (tree, marking, decision.game.raw.clone())
}

fn trigger(raw: &Ir) -> Ir {
    let mut objects = raw.get("stack").items().iter();
    let found = objects.find(|o| o.get("abilityKind").truthy());
    found.expect("the trigger").clone()
}

/// The same object, set off by this player, or by nobody it names.
fn set_off_by(item: &Ir, player: Option<&str>) -> Ir {
    let told = item.get("decisions").without(&["triggeringPlayerId"]);
    let told = player.map_or(told.clone(), |id| told.with("triggeringPlayerId", id));
    item.with("decisions", told)
}

/// What each player loses between two markings.
fn lost(from: &Marking, to: &Marking) -> [f64; 2] {
    let life = |m: &Marking, q: &str| {
        let of = |place: &str| m.at(Sym::from(format!("{place}:{q}")));
        of("startLife") + of("lifeGained") - of("lifeLost")
    };
    PLAYERS.map(|q| life(from, q) - life(to, q))
}

#[test]
fn the_player_who_set_it_off_is_the_one_it_acts_on() {
    let cards = cards();
    for (card, damage) in [(TABLET.0, 1.0), (PILLAR.0, 2.0)] {
        for controller in PLAYERS {
            for by in PLAYERS {
                let told = format!("{card} of {controller}, set off by {by}");
                let mut found = vec![];
                let place = position(card, controller, by, 20);
                let engine = played(&cards, &place, |state, request| {
                    let (tree, marking, raw) = read(&cards, state, request);
                    let ways = ways(&tree, &marking, &trigger(&raw), Sym::new(controller));
                    assert!(ways.unread.is_none(), "{told}");
                    for (_, effect) in &ways.moves {
                        let after = tree.net.settle(&tree.net.fire(&marking, effect));
                        found.push(lost(&marking, &after));
                    }
                });
                let wanted = PLAYERS.map(|q| if q == by { damage } else { 0.0 });
                assert_eq!(engine, wanted, "{told}, in the Engine");
                assert!(!found.is_empty(), "{told}: not read");
                assert!(
                    found.iter().all(|lost| *lost == engine),
                    "{told}: {found:?}"
                );
            }
        }
    }
}

/// At 1 life, their Tablet kills me in my upkeep, not in theirs. My Bears win this turn if I live: were there nothing to win,
/// the next upkeep would kill me all the same, and the counter would change nothing.
#[test]
fn i_counter_the_trigger_that_is_for_me() {
    let cards = cards();
    for by in PLAYERS {
        let (mut taken, mut weighed) = (String::new(), String::new());
        // (the Engine stops at my death: what it cost is not asked)
        let mut place = position(TABLET.0, "opponent", by, 1);
        place["players"][1]["life"] = json!(2);
        let field = place["players"][0]["battlefield"].as_array_mut();
        field.expect("my board").push(at(BEARS.0, json!({})));
        let mut seen = false;
        cards.play_turns(&place, 2, |state, request| {
            let waits = state.stack.iter().any(|o| o.ability_kind.is_some());
            if request.kind == DecisionKind::Priority && waits && request.player_id == "me" {
                seen = true;
                let agent = cards.agent();
                let option = answer(&agent, state, request);
                let why = agent.decision_record().map(|record| record.py_str());
                taken = request.options[option].label.clone();
                weighed = format!("{why:?}");
                return None;
            }
            Some(nothing(request))
        });
        assert!(seen, "the trigger was on the stack at a priority of mine");
        assert_eq!(
            taken.contains("Stifle"),
            by == "me",
            "set off by {by}: {taken}, {weighed}"
        );
    }
}

#[test]
fn a_player_who_is_not_told_is_counted() {
    let cards = cards();
    for card in [TABLET.0, PILLAR.0] {
        for controller in PLAYERS {
            let place = position(card, controller, controller, 20);
            played(&cards, &place, |state, request| {
                let (tree, marking, raw) = read(&cards, state, request);
                let item = set_off_by(&trigger(&raw), None);
                let found = ways(&tree, &marking, &item, Sym::new(controller));
                assert!(found.moves.is_empty(), "{card} of {controller}");
                assert_eq!(found.unread, Some(player_unread(card.into())));
                let counted = RefCell::new(vec![]);
                let count = |what: &str| counted.borrow_mut().push(what.to_owned());
                let raw = raw.with("stack", Ir::list([item]));
                let objects = read_stack(&tree, &marking, &raw, "me".into(), &count);
                assert!(objects.is_none_or(|all| all.iter().all(|o| !o.read)));
                assert_eq!(*counted.borrow(), [player_unread(card.into())]);
            });
        }
    }
}

/// Two like triggers of one card, each set off by a player: they are not one object read twice.
#[test]
fn like_triggers_of_two_players_are_read_apart() {
    let cards = cards();
    let place = position(TABLET.0, "opponent", "me", 20);
    played(&cards, &place, |state, request| {
        let (tree, marking, raw) = read(&cards, state, request);
        let item = trigger(&raw);
        // (the last of the stack resolves first)
        let both = ["opponent", "me"].map(|by| set_off_by(&item, Some(by)));
        let raw = raw.with("stack", Ir::list(both));
        let objects = read_stack(&tree, &marking, &raw, "me".into(), &|what| panic!("{what}"));
        let objects = objects.expect("the stack is read");
        let each: Vec<_> = objects
            .iter()
            .map(|o| lost(&marking, &tree.resout(&marking, &o.obj)))
            .collect();
        assert_eq!(each, [[1.0, 0.0], [0.0, 1.0]]);
    });
}

/// A trigger with one place, whoever sets it off, asks for no player.
#[test]
fn a_trigger_of_one_player_is_read_as_before() {
    let cards = cards();
    for controller in PLAYERS {
        let place = position(ARENA.0, controller, controller, 20);
        played(&cards, &place, |state, request| {
            let (tree, marking, raw) = read(&cards, state, request);
            let item = trigger(&raw);
            let ids = |item: &Ir| -> Vec<Sym> {
                let found = ways(&tree, &marking, item, Sym::new(controller));
                assert!(found.unread.is_none());
                found.moves.iter().map(|(t, _)| t.id).collect()
            };
            let told = ids(&item);
            assert!(!told.is_empty());
            assert_eq!(ids(&set_off_by(&item, None)), told);
        });
    }
}
