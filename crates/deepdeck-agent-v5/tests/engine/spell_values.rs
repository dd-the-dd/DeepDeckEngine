//! A trigger on the stack that reads the mana value of the spell that made it trigger (CR 202.3): the tree resolves it with
//! that value, and says when it does not know it.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::stack::{Ways, player_unread, read_stack, value_unread, ways};
use deepdeck_agent_v5::search::turn_tree::TurnTree;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::{Ir, Marking, Sym, ir};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const PIKER: Printed = (
    "Goblin Piker",
    "Creature — Goblin Warrior",
    "{1}{R}",
    "2/1",
    "",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const BLAZE: Printed = (
    "Blaze",
    "Sorcery",
    "{X}{R}",
    "",
    "Blaze deals X damage to any target.",
);
const BALANCE: Printed = (
    "Powerbalance",
    "Enchantment",
    "{R}{R}",
    "",
    "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, you may cast that card without paying its mana cost if the two spells have the same mana value.",
);

fn cards() -> Match {
    let deck = [MOUNTAIN, PIKER, GIANT, BOLT, BLAZE, BALANCE];
    Match::new(&deck, &deck)
}

/// The opponent about to cast this spell, my enchantment in play, Hill Giants on top of my library, a Bolt to answer with.
fn position(spell: &str) -> Value {
    let giants = vec![json!({"definitionId": "Hill Giant"}); 8];
    let land = || at("Mountain", json!({}));
    json!({"turnNumber": 4, "activePlayerId": "opponent", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "library": giants, "hand": [{"definitionId": "Lightning Bolt"}],
         "battlefield": [at("Powerbalance", json!({})), land()]},
        {"playerId": "opponent", "life": 20, "library": giants, "hand": [{"definitionId": spell}],
         "battlefield": [land(), land(), land(), land()]},
    ]})
}

/// Plays the spell; `look` sees my first priority with the trigger on the stack. Whether a Hill Giant of mine came into
/// play: bit n of `answers` says whether my question n is answered by its last option or by its first.
fn played(
    spell: &str,
    answers: usize,
    mut look: impl FnMut(&GameState, &EngineDecisionRequest),
) -> bool {
    let (mut cast, mut seen, mut mine, mut asked) = (false, false, false, 0);
    cards().play(&position(spell), |state, request| {
        let me = state.players.iter().find(|p| p.id == "me").expect("me");
        mine |= me
            .battlefield
            .iter()
            .any(|c| c.definition.name == "Hill Giant");
        if request.kind != DecisionKind::Priority {
            if request.player_id != "me" {
                return Some(0);
            }
            let last = answers >> asked & 1 == 1;
            asked += 1;
            return Some(if last { request.options.len() - 1 } else { 0 });
        }
        let trigger = state.stack.iter().any(|o| o.ability_kind.is_some());
        if trigger && !seen && request.player_id == "me" {
            seen = true;
            look(state, request);
        }
        if request.player_id == "opponent" && !cast {
            cast = true;
            let named = request.options.iter().position(|o| {
                o.label.contains(spell) && !o.label.to_lowercase().starts_with("pass")
            });
            return Some(named.expect("the spell is offered"));
        }
        Some(nothing(request))
    });
    assert!(seen, "the trigger was on the stack at a priority of mine");
    mine
}

/// The tree, what it reads of the position, and the trigger's object on the stack.
fn read(state: &GameState, request: &EngineDecisionRequest) -> (Rc<TurnTree>, Rc<Marking>, Ir) {
    read_with(&cards(), state, request)
}
fn read_with(
    cards: &Match,
    state: &GameState,
    request: &EngineDecisionRequest,
) -> (Rc<TurnTree>, Rc<Marking>, Ir) {
    let (net, agent) = (cards.net(), cards.agent());
    let decision = asked(state, request);
    let marking = Rc::new(agent.planner.marking(&net, &decision));
    let seat = agent.planner.tables(&net);
    let tree = TurnTree::new(
        &Rc::new(WinShare::new(seat, None, Rc::new(|| 0.0))),
        &[],
        &[],
    );
    (tree, marking, decision.game.raw.clone())
}
fn trigger(raw: &Ir) -> Ir {
    let stack = raw.get("stack").items().iter();
    let mut objects = stack.filter(|o| o.get("abilityKind").truthy());
    objects.next().expect("the trigger").clone()
}
fn me() -> Sym {
    Sym::new("me")
}

/// The trigger's one place each way takes, the same for all.
fn place(found: &Ways) -> String {
    let taken = |t: &deepdeck_net::Transition| {
        let mut places = t.inputs.iter().map(|(p, _)| p.to_string());
        places.find(|p| p.starts_with("trig:")).expect("its place")
    };
    let mut places: Vec<String> = found.moves.iter().map(|(t, _)| taken(t)).collect();
    places.dedup();
    assert_eq!(places.len(), 1, "{places:?}");
    places.remove(0)
}

#[test]
fn the_value_of_the_spell_says_whether_the_card_may_be_cast() {
    for (spell, value) in [("Hill Giant", 4), ("Goblin Piker", 2)] {
        let mut offers = false;
        let first = played(spell, 0, |state, request| {
            let (tree, marking, raw) = read(state, request);
            let found = ways(&tree, &marking, &trigger(&raw), me());
            assert!(found.unread.is_none());
            assert!(place(&found).ends_with(&format!(":0@{value}")));
            offers = found.moves.iter().any(|(_, effect)| {
                let after = tree.net.settle(&tree.net.fire(&marking, effect));
                tree.net.enabled_transitions(&after).iter().any(|t| {
                    t.is("draw")
                        && t.card == Some("Hill Giant".into())
                        && t.outputs.iter().any(|(p, _)| p.starts_with("given"))
                })
            });
        });
        let cast = first || (1..8).any(|answers| played(spell, answers, |_, _| {}));
        assert_eq!(cast, spell == "Hill Giant", "{spell}, in the Engine");
        assert_eq!(offers, cast, "{spell}");
    }
}

#[test]
fn a_spell_cast_with_x_names_its_own_place() {
    played("Hill Giant", 0, |state, request| {
        let (tree, marking, raw) = read(state, request);
        // (the same trigger, made by a Blaze; the last X is larger than any the net writes)
        for x in [0_i64, 3, 60] {
            let told = ir!({
                "triggeringSpellManaValue": x + 1, "triggeringSpellXValue": x, "triggeringSpellManaCost": "{X}{R}"
            });
            let item = trigger(&raw).with("decisions", told);
            let found = ways(&tree, &marking, &item, me());
            println!("X {x}: unread {:?}, {} moves", found.unread, found.moves.len());
            for p in tree.net.places.keys().filter(|p| p.starts_with("trig:me:Powerbalance")) {
                println!("PLACE {p}");
            }
            for t in tree.net.transitions.values() {
                if t.card == Some("Blaze".into()) || t.card == Some("Powerbalance".into()) {
                    println!("MOVE {} {:?} {:?} {:?}", t.id, t.inputs, t.outputs, t.provenance);
                }
            }
            let numbers = tree.net.transitions.numbers.iter();
            println!("UNEVEN {:?}", numbers.flat_map(|n| n.uneven.clone()).collect::<Vec<_>>());
            let place = place(&found);
            // (X = 0: a spell of value 1 without X says the same)
            let plain = x == 0 && place.ends_with(":0@1");
            assert!(plain || place.ends_with(&format!(":0@1:x{x}")), "{place}");
        }
    });
}

#[test]
fn a_value_that_is_not_told_is_counted() {
    played("Hill Giant", 0, |state, request| {
        let (tree, marking, raw) = read(state, request);
        let counted = RefCell::new(vec![]);
        let count = |what: &str| counted.borrow_mut().push(what.to_owned());
        read_stack(&tree, &marking, &raw, me(), &count);
        assert!(counted.borrow().is_empty(), "{counted:?}");
        // no value, then one no spell of these decks has
        for told in [ir!({}), ir!({"triggeringSpellManaValue": 77_i64})] {
            let item = trigger(&raw).with("decisions", told);
            let found = ways(&tree, &marking, &item, me());
            assert!(found.moves.is_empty());
            assert_eq!(found.unread, Some(value_unread("Powerbalance".into())));
            let stack = raw.get("stack").items().iter().map(|o| {
                if o.get("abilityKind").truthy() {
                    item.clone()
                } else {
                    o.clone()
                }
            });
            let raw = raw.with("stack", Ir::list(stack));
            counted.borrow_mut().clear();
            read_stack(&tree, &marking, &raw, me(), &count);
            assert_eq!(*counted.borrow(), [value_unread("Powerbalance".into())]);
        }
    });
}

/// The decks with the trigger of any player's spells, which also acts on that player; and its rule.
fn of_any_player() -> (Match, Ir) {
    let mut cards = cards();
    let mut rule = Value::Null;
    for card in cards.decks.iter_mut().flatten() {
        if card.name != "Powerbalance" {
            continue;
        }
        card.rules[0]["event"] = json!({"kind": "spellCast", "anyPlayer": true, "where": null});
        let effects = card.rules[0]["effects"].as_array_mut().expect("effects");
        effects.push(json!({
            "kind": "loseLife", "player": {"kind": "triggeringPlayer"}, "amount": {"kind": "integer", "value": 1}
        }));
        rule = card.rules[0].clone();
    }
    let rule = Ir::parse(&rule.to_string()).expect("a rule");
    (cards, rule)
}

/// This trigger, its card's one rule another.
fn with_rule(item: &Ir, rule: &Ir) -> Ir {
    let card = item.get("card");
    let rules = Ir::list([rule.clone()]);
    let definition = card.get("definition").with("rules", rules);
    item.with("card", card.with("definition", definition))
        .with("abilityRule", rule.clone())
}

/// A trigger of any player's spells that acts on that player has a place for the other player's: the caster says which.
#[test]
fn the_caster_says_which_place_when_the_trigger_tells_the_players_apart() {
    let (cards, rule) = of_any_player();
    // (the position is the Engine's, the trigger that waits there is the changed one)
    played("Hill Giant", 0, |state, request| {
        let (tree, marking, raw) = read_with(&cards, state, request);
        let item = trigger(&raw);
        let item = with_rule(&item, &rule);
        for (caster, end) in [("opponent", ":0:opponent@4"), ("me", ":0@4")] {
            let told = item.get("decisions").with("triggeringPlayerId", caster);
            let found = ways(&tree, &marking, &item.with("decisions", told), me());
            assert!(place(&found).ends_with(end), "{caster}");
        }
        let told = ir!({"triggeringSpellManaValue": 4_i64});
        let found = ways(&tree, &marking, &item.with("decisions", told), me());
        assert!(found.moves.is_empty());
        assert_eq!(found.unread, Some(player_unread("Powerbalance".into())));
    });
}

/// The player first, then the value: `index:player@v`. Each pair has its one place, and what is missing is what is counted.
#[test]
fn the_player_and_the_value_name_one_place() {
    let (cards, rule) = of_any_player();
    played("Hill Giant", 0, |state, request| {
        let (tree, marking, raw) = read_with(&cards, state, request);
        let item = with_rule(&trigger(&raw), &rule);
        let found = |caster: &str, value: i64| {
            let told = ir!({"triggeringPlayerId": caster, "triggeringSpellManaValue": value});
            ways(&tree, &marking, &item.with("decisions", told), me())
        };
        for (caster, player) in [("me", ""), ("opponent", ":opponent")] {
            // (a Goblin Piker's, a Hill Giant's)
            for value in [2, 4] {
                let one = found(caster, value);
                assert!(one.unread.is_none());
                assert_eq!(
                    place(&one),
                    format!("trig:me:Powerbalance:0{player}@{value}")
                );
            }
            // (no spell of these decks)
            let none = found(caster, 77);
            assert!(none.moves.is_empty());
            assert_eq!(none.unread, Some(value_unread("Powerbalance".into())));
        }
    });
}
