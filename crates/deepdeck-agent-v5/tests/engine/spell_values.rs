//! A trigger on the stack that reads the mana value of the spell that made it trigger (CR 202.3): the tree resolves it with
//! that value, and says when it does not know it.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::stack::{Ways, read_stack, value_unread, ways};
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
/// play, my questions answered by their first option or by their last.
fn played(
    spell: &str,
    last: bool,
    mut look: impl FnMut(&GameState, &EngineDecisionRequest),
) -> bool {
    let (mut cast, mut seen, mut mine) = (false, false, false);
    cards().play(&position(spell), |state, request| {
        let me = state.players.iter().find(|p| p.id == "me").expect("me");
        mine |= me
            .battlefield
            .iter()
            .any(|c| c.definition.name == "Hill Giant");
        if request.kind != DecisionKind::Priority {
            let whose = request.player_id == "me" && last;
            return Some(if whose { request.options.len() - 1 } else { 0 });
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
        let first = played(spell, false, |state, request| {
            let (tree, marking, raw) = read(state, request);
            let found = ways(&tree, &marking, &trigger(&raw), me());
            assert!(found.value_unread.is_none());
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
        let cast = first || played(spell, true, |_, _| {});
        assert_eq!(cast, spell == "Hill Giant", "{spell}, in the Engine");
        assert_eq!(offers, cast, "{spell}");
    }
}

#[test]
fn a_spell_cast_with_x_names_its_own_place() {
    played("Hill Giant", false, |state, request| {
        let (tree, marking, raw) = read(state, request);
        // (the same trigger, made by a Blaze; the last X is larger than any the net writes)
        for x in [0_i64, 3, 60] {
            let told = ir!({
                "triggeringSpellManaValue": x + 1, "triggeringSpellXValue": x, "triggeringSpellManaCost": "{X}{R}"
            });
            let item = trigger(&raw).with("decisions", told);
            let found = ways(&tree, &marking, &item, me());
            assert!(place(&found).ends_with(&format!(":0@1:x{x}")), "X = {x}");
        }
    });
}

#[test]
fn a_value_that_is_not_told_is_counted() {
    played("Hill Giant", false, |state, request| {
        let (tree, marking, raw) = read(state, request);
        let counted = RefCell::new(vec![]);
        let count = |what: &str| counted.borrow_mut().push(what.to_owned());
        read_stack(&tree, &marking, &raw, me(), &count);
        assert!(counted.borrow().is_empty(), "{counted:?}");
        // no value, then one no spell of these decks has
        for told in [ir!({}), ir!({"triggeringSpellManaValue": 77})] {
            let item = trigger(&raw).with("decisions", told);
            let found = ways(&tree, &marking, &item, me());
            assert!(found.moves.is_empty());
            assert_eq!(found.value_unread, Some("Powerbalance".into()));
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

/// A trigger of any player's spells that acts on that player has a place for the other player's: the caster says which.
#[test]
fn the_caster_says_which_place_when_the_trigger_tells_the_players_apart() {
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
    // (the position is the Engine's, the trigger that waits there is the changed one)
    played("Hill Giant", false, |state, request| {
        let (tree, marking, raw) = read_with(&cards, state, request);
        let item = trigger(&raw);
        let card = item.get("card");
        let definition = card
            .get("definition")
            .with("rules", Ir::list([rule.clone()]));
        let item = item
            .with("card", card.with("definition", definition))
            .with("abilityRule", rule.clone());
        for (caster, end) in [("opponent", ":0:opponent@4"), ("me", ":0@4")] {
            let told = item.get("decisions").with("triggeringPlayerId", caster);
            let found = ways(&tree, &marking, &item.with("decisions", told), me());
            assert!(place(&found).ends_with(end), "{caster}");
        }
        let told = ir!({"triggeringSpellManaValue": 4_i64});
        let found = ways(&tree, &marking, &item.with("decisions", told), me());
        assert!(found.moves.is_empty());
        assert_eq!(found.value_unread, Some("Powerbalance".into()));
    });
}
