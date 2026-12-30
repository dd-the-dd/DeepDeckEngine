//! The amount a trigger's event told ("that much", CR 608.2h), read from the trigger on the stack: each its own, as the Engine
//! does it, and counted when it is not told.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::stack::{amount_unread, read_stack, ways};
use deepdeck_agent_v5::search::turn_tree::{Objet, TurnTree};
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::{Ir, Marking, Sym, constant};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const BOND: Printed = (
    "Sanguine Bond",
    "Enchantment",
    "{3}{B}{B}",
    "",
    "Whenever you gain life, target opponent loses that much life.",
);
const BLESSING: Printed = (
    "Chaplain's Blessing",
    "Sorcery",
    "{W}",
    "",
    "You gain 5 life.",
);
const MERCY: Printed = (
    "Angel's Mercy",
    "Instant",
    "{2}{W}{W}",
    "",
    "You gain 7 life.",
);
const SELKIE: Printed = (
    "Cold-Eyed Selkie",
    "Creature — Merfolk Rogue",
    "{1}{G/U}{G/U}",
    "1/1",
    "Islandwalk (This creature can't be blocked as long as defending player controls an Island.)\nWhenever Cold-Eyed Selkie deals combat damage to a player, you may draw that many cards.",
);
/// The Engine asks a priority of a player who can do something with it: I always can.
const OPT: Printed = ("Opt", "Instant", "{U}", "", "Scry 1.\nDraw a card.");
const PLAYERS: [&str; 2] = ["me", "opponent"];

fn cards() -> Match {
    let deck = [ISLAND, PLAINS, BOND, BLESSING, MERCY, SELKIE, OPT];
    Match::new(&deck, &deck)
}

fn library() -> Value {
    json!(vec![json!({"definitionId": "Island"}); 12])
}

/// `player` about to cast this spell beside a Sanguine Bond of theirs. I hold an Opt, with an Island left whatever is paid.
fn gaining(player: &str, spell: &str) -> Value {
    let players = PLAYERS.map(|id| {
        let (mut hand, mut field) = (vec![], vec![at("Island", json!({})); 3]);
        if id == "me" {
            hand.push(json!({"definitionId": OPT.0}));
        }
        if id == player {
            hand.push(json!({"definitionId": spell}));
            field.push(at("Sanguine Bond", json!({})));
            field.extend((0..4).map(|_| at("Plains", json!({}))));
        }
        json!({"playerId": id, "life": 20, "library": library(), "hand": hand, "battlefield": field})
    });
    json!({"turnNumber": 4, "activePlayerId": player, "step": "precombatMain", "players": players})
}

/// Plays it, `word` naming the first option taken: `look` sees my first priority with the trigger on the stack. The game then,
/// and once the trigger has resolved.
fn played(
    cards: &Match,
    position: &Value,
    word: &str,
    mut look: impl FnMut(&GameState, &EngineDecisionRequest),
) -> [GameState; 2] {
    let (mut taken, mut before, mut after) = (false, None, None);
    cards.play(position, |state, request| {
        let waits = state.stack.iter().any(|o| o.ability_kind.is_some());
        let priority = request.kind == DecisionKind::Priority;
        if before.is_some() && !waits && priority {
            after = Some(state.clone());
            return None;
        }
        if priority && waits && before.is_none() && request.player_id == "me" {
            before = Some(state.clone());
            look(state, request);
        }
        let named = request
            .options
            .iter()
            .position(|o| o.label.contains(word) && !o.label.to_lowercase().starts_with("pass"));
        if let Some(named) = named.filter(|_| !taken) {
            taken = true;
            return Some(named);
        }
        if before.is_some() && !priority {
            // ("you may": it is done)
            let done = json!(true);
            let yes = request
                .options
                .iter()
                .position(|o| o.decisions.get("performOptionalAction") == Some(&done));
            return Some(yes.unwrap_or(0));
        }
        Some(nothing(request))
    });
    let before = before.expect("the trigger was on the stack at a priority of mine");
    [before, after.expect("the trigger resolved")]
}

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

/// The trigger's object on the stack.
fn trigger(raw: &Ir) -> Ir {
    let mut objects = raw.get("stack").items().iter();
    let found = objects.find(|o| o.get("abilityKind").truthy());
    found.expect("the trigger").clone()
}

fn telling(item: &Ir, amount: i64) -> Ir {
    let told = item.get("decisions").with("lifeGainedAmount", amount);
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
fn as_much_life_is_lost_as_was_gained() {
    let cards = cards();
    for (spell, gained) in [(BLESSING.0, 5.0), (MERCY.0, 7.0)] {
        for player in PLAYERS {
            let told = format!("{spell} of {player}");
            let mut found = vec![];
            let [before, after] =
                played(&cards, &gaining(player, spell), spell, |state, request| {
                    let (tree, marking, raw) = read(&cards, state, request);
                    let ways = ways(&tree, &marking, &trigger(&raw), Sym::new(player));
                    assert!(ways.unread.is_none(), "{told}");
                    for (_, effect) in &ways.moves {
                        let after = tree.net.settle(&tree.net.fire(&marking, effect));
                        found.push(lost(&marking, &after));
                    }
                });
            let life = |state: &GameState| {
                PLAYERS.map(|id| {
                    let player = state.players.iter().find(|p| p.id == id);
                    f64::from(player.expect("a player").life)
                })
            };
            let (before, after) = (life(&before), life(&after));
            let engine = [before[0] - after[0], before[1] - after[1]];
            let wanted = PLAYERS.map(|id| if id == player { 0.0 } else { gained });
            assert_eq!(engine, wanted, "{told}, in the Engine");
            assert!(!found.is_empty(), "{told}: not read");
            assert!(
                found.iter().all(|lost| *lost == engine),
                "{told}: {found:?}"
            );
        }
    }
}

/// What it did when it was read cannot be done any more: what the same trigger does now has the same amount (CR 608.2h).
#[test]
fn a_trigger_read_again_keeps_its_amount() {
    let cards = cards();
    let place = gaining("me", BLESSING.0);
    played(&cards, &place, BLESSING.0, |state, request| {
        let (tree, marking, raw) = read(&cards, state, request);
        let ways = ways(&tree, &marking, &trigger(&raw), "me".into());
        assert!(!ways.moves.is_empty());
        for (way, effect) in &ways.moves {
            let mut never = (**effect).clone();
            never.reads.push(("nothing:here".into(), constant(1.0)));
            let object = Objet::Effet(way.clone(), Arc::new(never));
            assert!(tree.resout_si(&marking, &object).is_none(), "{}", way.id);
            let after = tree.resout(&marking, &object);
            assert_eq!(lost(&marking, &after), [0.0, 5.0], "{}", way.id);
        }
    });
}

/// Two like triggers, each of its own amount: they are not one object read twice.
#[test]
fn each_trigger_has_its_own_amount() {
    let cards = cards();
    let place = gaining("opponent", BLESSING.0);
    played(&cards, &place, BLESSING.0, |state, request| {
        let (tree, marking, raw) = read(&cards, state, request);
        let item = trigger(&raw);
        // (the last of the stack resolves first)
        let raw = raw.with("stack", Ir::list([telling(&item, 2), telling(&item, 5)]));
        let objects = read_stack(&tree, &marking, &raw, "me".into(), &|what| panic!("{what}"));
        let objects = objects.expect("the stack is read");
        let each: Vec<_> = objects
            .iter()
            .map(|o| lost(&marking, &tree.resout(&marking, &o.obj)))
            .collect();
        assert_eq!(each, [[5.0, 0.0], [2.0, 0.0]]);
    });
}

#[test]
fn an_amount_that_is_not_told_is_counted() {
    let cards = cards();
    for player in PLAYERS {
        let place = gaining(player, BLESSING.0);
        played(&cards, &place, BLESSING.0, |state, request| {
            let (tree, marking, raw) = read(&cards, state, request);
            let item = trigger(&raw);
            let told = item.get("decisions").without(&["lifeGainedAmount"]);
            let item = item.with("decisions", told);
            let found = ways(&tree, &marking, &item, Sym::new(player));
            assert!(found.moves.is_empty());
            assert_eq!(found.unread, Some(amount_unread(BOND.0.into())));
            let counted = RefCell::new(vec![]);
            let count = |what: &str| counted.borrow_mut().push(what.to_owned());
            let raw = raw.with("stack", Ir::list([item]));
            let objects = read_stack(&tree, &marking, &raw, "me".into(), &count);
            assert!(objects.is_none_or(|all| all.iter().all(|o| !o.read)));
            assert_eq!(*counted.borrow(), [amount_unread(BOND.0.into())]);
        });
    }
}

/// The damage dealt, not the power printed: a Selkie grown to 3/3 draws three.
#[test]
fn as_many_cards_are_drawn_as_damage_was_dealt() {
    let cards = cards();
    let selkie = at("Cold-Eyed Selkie", json!({"counters": {"+1/+1": 2}}));
    let place = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "declareAttackers", "beginStep": true,
        "players": [
            {"playerId": "me", "life": 20, "library": library(), "hand": [{"definitionId": OPT.0}],
             "battlefield": [selkie, at("Island", json!({}))]},
            {"playerId": "opponent", "life": 20, "library": library(), "battlefield": [at("Island", json!({}))]},
        ],
    });
    let mut found = vec![];
    let [before, after] = played(&cards, &place, "Attack with", |state, request| {
        let (tree, marking, raw) = read(&cards, state, request);
        let ways = ways(&tree, &marking, &trigger(&raw), "me".into());
        assert!(ways.unread.is_none());
        let asked = |m: &Marking| m.at("drawReq:me".into());
        for (way, effect) in &ways.moves {
            if !way.told("declined").truthy() {
                let after = tree.net.fire(&marking, effect);
                found.push(asked(&after) - asked(&marking));
            }
        }
    });
    let drawn = after.players[0].hand.len() - before.players[0].hand.len();
    assert_eq!(drawn, 3, "in the Engine");
    assert!(!found.is_empty(), "not read");
    assert!(found.iter().all(|n| *n == drawn as f64), "{found:?}");
}
