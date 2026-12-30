//! The mana a countered spell leaves, its delayed trigger on the stack (CR 603.7): the tree resolves it with the amount the
//! Engine fixed (CR 608.2h), and says when it cannot tell which trigger it is.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::stack::{read_stack, value_unread, ways};
use deepdeck_agent_v5::search::turn_tree::TurnTree;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::{Ir, Marking, Sym, Transition};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const DRAIN: Printed = (
    "Mana Drain",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell. At the beginning of your next main phase, add an amount of {C} equal to that spell's mana value.",
);
const CAPTURE: Printed = (
    "Plasm Capture",
    "Instant",
    "{G}{G}{U}{U}",
    "",
    "Counter target spell. At the beginning of your next first main phase, add X mana in any combination of colors, where X is that spell's mana value.",
);

/// Something I may cast at any time: a player who can do nothing is not asked.
const CHARM: Printed = ("Idle Charm", "Instant", "{0}", "", "You gain 1 life.");

/// I counter the other player's Bears; `look` sees my first priority with the trigger on the stack, in my main phase. The
/// mana in my pool once the Engine has resolved it.
fn countered(
    cards: &Match,
    counterspell: &str,
    mut look: impl FnMut(&GameState, &EngineDecisionRequest),
) -> usize {
    let library = vec![json!({"definitionId": "Island"}); 8];
    let land = |name| at(name, json!({}));
    let place = json!({"turnNumber": 4, "activePlayerId": "opponent", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "library": library, "hand": [{"definitionId": counterspell}, {"definitionId": "Idle Charm"}],
         "battlefield": [land("Island"), land("Island"), land("Forest"), land("Forest")]},
        {"playerId": "opponent", "life": 20, "library": library, "hand": [{"definitionId": "Grizzly Bears"}],
         "battlefield": [land("Forest"), land("Forest")]},
    ]});
    let (mut cast, mut answered, mut seen, mut pool) = (false, false, false, None);
    cards.play_turns(&place, 2, |state, request| {
        if request.kind != DecisionKind::Priority {
            return Some(0);
        }
        let mine = request.player_id == "me";
        let named = |name: &str| {
            let found = request.options.iter().position(|o| {
                o.label.contains(name) && !o.label.to_lowercase().starts_with("pass")
            });
            Some(found.expect("the spell is offered"))
        };
        if !mine && !cast {
            cast = true;
            return named("Grizzly Bears");
        }
        if mine && !answered && !state.stack.is_empty() {
            answered = true;
            return named(counterspell);
        }
        let waits = state.stack.iter().any(|o| o.ability_kind.is_some());
        if mine && waits && !seen {
            seen = true;
            look(state, request);
        } else if mine && seen && !waits {
            let me = state.players.iter().find(|p| p.id == "me").expect("me");
            pool = Some(me.mana_pool.len());
            return None;
        }
        Some(nothing(request))
    });
    assert!(seen, "the trigger was on the stack at a priority of mine");
    pool.expect("my main phase goes on")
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

#[test]
fn the_mana_on_the_stack_is_what_the_engine_adds() {
    let me = Sym::new("me");
    for counterspell in [DRAIN, CAPTURE] {
        let deck = [ISLAND, FOREST, BEARS, CHARM, counterspell];
        let cards = Match::new(&deck, &deck);
        let name = counterspell.0;
        let mut added = 0.0;
        let pool = countered(&cards, name, |state, request| {
            let (tree, marking, raw) = read(&cards, state, request);
            let found = ways(&tree, &marking, &trigger(&raw), me);
            assert!(found.unread.is_none(), "{name}");
            let [(_, effect)] = &found.moves[..] else {
                panic!("{name}: {} ways", found.moves.len());
            };
            let place = sym(name);
            let mut after = tree.net.fire(&marking, effect);
            assert_eq!(after.at(place), 2.0, "{name}");
            while after.at(place) > 0.0 {
                let able = |t: &&Arc<Transition>| t.takes(place) && tree.net.enabled(&after, t);
                let t = tree.net.transitions.values().find(able);
                let t = t.expect("a way to add it").clone();
                after = tree.net.fire(&after, &t);
            }
            added = after.at("mana:me".into()) - marking.at("mana:me".into());
            let counted = RefCell::new(vec![]);
            let count = |what: &str| counted.borrow_mut().push(what.to_owned());
            let objects = read_stack(&tree, &marking, &raw, me, &count).expect("the stack");
            assert!(objects.len() == 1 && objects[0].read, "{name}");
            assert!(counted.borrow().is_empty(), "{counted:?}");
        });
        assert_eq!(pool, 2, "{name}, in the Engine");
        assert_eq!(added, pool as f64, "{name}");
    }
}

/// Another delayed trigger of the card, or two lines that make the same one: nothing says which it is.
#[test]
fn a_trigger_that_is_not_told_apart_is_counted() {
    let me = Sym::new("me");
    let deck = [ISLAND, FOREST, BEARS, CHARM, DRAIN];
    let cards = Match::new(&deck, &deck);
    countered(&cards, "Mana Drain", |state, request| {
        let (tree, marking, raw) = read(&cards, state, request);
        let item = trigger(&raw);
        let (card, rule) = (item.get("card"), item.get("abilityRule"));
        let definition = card.get("definition");
        let effect = &rule.get("effects").items()[0];
        let red = effect.with("mana", effect.get("mana").with("symbol", "R"));
        let other = item.with("abilityRule", rule.with("effects", Ir::list([red])));
        let lines = definition.get("rules").items();
        let twice = Ir::list(lines.iter().chain(lines).cloned());
        let twice = item.with(
            "card",
            card.with("definition", definition.with("rules", twice)),
        );
        for item in [other, twice] {
            let found = ways(&tree, &marking, &item, me);
            assert!(found.moves.is_empty());
            assert_eq!(found.unread, Some(value_unread("Mana Drain".into())));
            let counted = RefCell::new(vec![]);
            let count = |what: &str| counted.borrow_mut().push(what.to_owned());
            read_stack(
                &tree,
                &marking,
                &raw.with("stack", Ir::list([item])),
                me,
                &count,
            );
            assert_eq!(*counted.borrow(), [value_unread("Mana Drain".into())]);
        }
    });
}

fn sym(name: &str) -> Sym {
    Sym::from(format!("trig:me:{name}:drained"))
}
