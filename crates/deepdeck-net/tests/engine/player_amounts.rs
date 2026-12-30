//! Amounts read of the players: the same payments and the same draws as the Engine.

use super::lasting::idle;
use super::turn_events::{card, ends, shown, tables};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "");
const PIKER: Printed = (
    "Goblin Piker",
    "Creature — Goblin Warrior",
    "{1}{R}",
    "2/1",
    "",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const COUNSEL: Printed = (
    "War Room",
    "Land",
    "",
    "",
    "{T}: Add {C}.\n{3}, {T}, Pay life equal to the number of colors in your commanders' color identity: Draw a card.",
);
const DEAL: Printed = (
    "Cut a Deal",
    "Sorcery",
    "{2}{W}",
    "",
    "Each opponent draws a card, then you draw a card for each opponent who drew a card this way.",
);
const TOWER: Printed = (
    "HELIOS One",
    "Land",
    "",
    "",
    "{T}: Add {C}.\n{1}, {T}: You get {E} (an energy counter).\n{3}, {T}, Pay X {E}, Sacrifice this land: Destroy target nonland permanent with mana value X. Activate only as a sorcery.",
);

const UNREAD: &str = "quantity:commanderColorIdentityCount";

fn deck(cards: &[Printed]) -> Vec<CardDefinition> {
    let mut all: Vec<_> = cards.iter().map(|c| compiled(*c)).collect();
    all.extend((0..40).map(|_| compiled(ISLAND)));
    all
}
fn position(permanent: &str, pool: &[&str], library: usize) -> Value {
    let cards = |n: usize| vec![json!({"definitionId": "Island"}); n];
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": pool, "battlefield": [at(permanent, json!({}))], "library": cards(9)},
        {"playerId": "opponent", "life": 20, "library": cards(library)},
    ]})
}
/// The marking after the first option of this kind that `wanted` accepts, once the stack is empty again.
fn after(
    table: &Table,
    position: &Value,
    kind: ActionKind,
    wanted: impl Fn(&GameState, &LegalAction) -> bool,
) -> Marking {
    let mut done = false;
    let (state, _) = table.play(position, |state, request| {
        if done && state.stack.is_empty() {
            return None;
        }
        if done {
            let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
            return Some(request.options.iter().position(pass).unwrap_or(0));
        }
        done = true;
        let mut options = request.options.iter();
        Some(
            options
                .position(|o| o.kind == kind && wanted(state, o))
                .expect("it is offered"),
        )
    });
    table.marking(&state, "me")
}
fn no_mana(_: &GameState, option: &LegalAction) -> bool {
    option.decisions.get("manaAbility") != Some(&json!(true))
}

#[test]
fn the_life_paid_is_the_colors_of_the_commander() {
    for (cost, colors) in [("{4}", 0.0), ("{2}{G}{U}", 2.0)] {
        let mut mine = deck(&[COUNSEL]);
        let mut leader = compiled(("Quiet Leader", "Legendary Creature — Elf", cost, "2/2", ""));
        leader.is_commander = true;
        mine.push(leader);
        let table = Table::of([mine.clone(), mine]);
        assert!(!table.net.unclassified.contains_key(&Sym::from(UNREAD)));
        let mut position = position("War Room", &["C", "C", "C"], 9);
        for player in 0..2 {
            position["players"][player]["command"] = json!([{"definitionId": "Quiet Leader"}]);
        }
        let (state, _) = table.play(&position, |_, _| None);
        let (net, start) = (table.net, table.marking(&state, "me"));
        let engine = after(&table, &position, ActionKind::ActivateAbility, no_mana);
        let life = |m: &Marking| m.of("startLife:me") + m.of("lifeGained:me") - m.of("lifeLost:me");
        assert_eq!(life(&engine), 20.0 - colors);
        let moves = net.enabled_transitions(&start);
        let ways: Vec<_> = moves
            .iter()
            .filter(|t| t.is("activate") && t.card == Some("War Room".into()))
            .collect();
        assert!(!ways.is_empty());
        for t in ways {
            assert_eq!(life(&net.fire(&start, t)), life(&engine), "{}", t.id);
        }
    }
}

/// A list that marks no commander does not say how much is paid: the net tells it.
#[test]
fn a_commander_that_is_not_marked_is_told() {
    let marked = |is: bool| {
        let mut cards = deck(&[COUNSEL]);
        let mut leader = compiled(("Quiet Leader", "Legendary Creature — Elf", "{4}", "2/2", ""));
        leader.is_commander = is;
        cards.push(leader);
        cards
    };
    for (mine, theirs) in [(false, false), (true, false), (false, true)] {
        let table = Table::of([marked(mine), marked(theirs)]);
        assert!(table.net.unclassified.contains_key(&Sym::from(UNREAD)));
        let parts = table.net.unread.get(&Sym::from("War Room"));
        assert!(parts.is_some_and(|parts| parts.iter().any(|p| p.starts_with(UNREAD))));
    }
}

#[test]
fn i_draw_for_the_opponent_who_drew() {
    let table = Table::of([deck(&[DEAL]), deck(&[DEAL])]);
    for (library, drawn) in [(5, 1.0), (0, 0.0)] {
        let mut position = position("Island", &["W", "W", "W"], library);
        position["players"][0]["hand"] = json!([{"definitionId": "Cut a Deal"}]);
        let (state, _) = table.play(&position, |_, _| None);
        let (net, start) = (table.net, table.marking(&state, "me"));
        if library > 0 {
            // (with no card left, the opponent has lost before anyone is asked again)
            let engine = after(&table, &position, ActionKind::CastSpell, |_, _| true);
            assert_eq!(engine.of("hand:me"), drawn);
        }
        let moves = net.enabled_transitions(&start);
        let ways: Vec<_> = moves.iter().filter(|t| t.is("cast")).collect();
        assert!(!ways.is_empty());
        for t in ways {
            let made = net.fire(&start, t);
            assert_eq!(made.of("drawReq:me"), drawn, "{}", t.id);
        }
    }
}

#[test]
fn the_counters_paid_are_the_mana_value_of_the_target() {
    let cards = [TOWER, PIKER, GIANT];
    let table = Table::of([deck(&cards), deck(&cards)]);
    for energy in [0, 1, 2, 3, 4, 5] {
        let mut position = position("HELIOS One", &["C", "C", "C"], 9);
        position["players"][0]["counters"] = json!({"energy": energy});
        position["players"][1]["battlefield"] =
            json!([at("Goblin Piker", json!({})), at("Hill Giant", json!({}))]);
        let (state, request) = table.play(&position, |_, _| None);
        let (net, start) = (table.net, table.marking(&state, "me"));
        let options = request
            .options
            .iter()
            .filter(|o| o.kind == ActionKind::ActivateAbility);
        let engine: BTreeSet<String> = options.flat_map(|o| targeted(&state, o)).collect();
        let moves = net.enabled_transitions(&start);
        let mut found = BTreeSet::new();
        for t in moves.iter().filter(|t| t.is("activate")) {
            let Some(target) = t.told("target").sym() else {
                continue;
            };
            let left = net.fire(&start, t).of("counters:me");
            let value = if target.starts_with("Hill Giant") {
                4.0
            } else {
                2.0
            };
            assert_eq!(left, f64::from(energy) - value, "{}", t.id);
            found.insert(target.to_string());
        }
        assert_eq!(found, engine, "{energy} counters");
        assert_eq!(
            found.len(),
            usize::from(energy >= 2) + usize::from(energy >= 4)
        );
    }
}

const BLAZE: Printed = (
    "Blaze",
    "Sorcery",
    "{X}{R}",
    "",
    "Blaze deals X damage to any target.",
);

/// One cast for each X and each target, for the mana it asks (CR 107.3a, 601.2b).
#[test]
fn the_damage_of_a_targeted_spell_is_the_x_paid() {
    let places = ["creatures:opponent", "life:me", "life:opponent", "mana:me"];
    let place = super::turn_events::position(
        "precombatMain",
        &["R", "R", "R", "R"],
        [
            json!({"hand": [card("Blaze")]}),
            json!({"battlefield": [at("Goblin Piker", json!({})), at("Hill Giant", json!({}))]}),
        ],
    );
    for table in tables(&[BLAZE], &[PIKER, GIANT]) {
        for x in 0_i64..=3 {
            for target in ["Goblin Piker", "Hill Giant", "opponent", "me"] {
                if (x, target) == (0, "me") {
                    continue; // (it does what the one on the opponent does: one move for both)
                }
                let mut before = None;
                let (state, _) = table.play(&place, |state, request| {
                    let free = request.player_id == "me"
                        && request.kind == DecisionKind::Priority
                        && state.stack.is_empty();
                    if !free {
                        return Some(idle(request));
                    }
                    if before.is_some() {
                        return None;
                    }
                    before = Some(state.clone());
                    let on = |o: &LegalAction| {
                        o.targets.values().any(|t| match t {
                            TargetRef::Player { player_id } => player_id == target,
                            TargetRef::Permanent { instance_id } => {
                                name_of(state, instance_id) == target
                            }
                            _ => false,
                        })
                    };
                    let mut options = request.options.iter();
                    let cast = options.position(|o| {
                        o.kind == ActionKind::CastSpell
                            && o.decisions.get("xValue") == Some(&json!(x))
                            && on(o)
                    });
                    Some(cast.expect("it is offered"))
                });
                let before = before.expect("my priority");
                let found = table.whole(|| {
                    let (net, start) = (table.net(), table.marking(&before, "me"));
                    let mut found = BTreeSet::new();
                    for t in net.enabled_transitions(&start) {
                        let on = ["target", "targetPlayer"]
                            .iter()
                            .any(|k| *t.told(k) == *target);
                        if t.is("cast") && *t.told("x") == Ir::Int(x) && on {
                            found.extend(ends(net, &net.fire(&start, &t), &places));
                        }
                    }
                    found
                });
                let engine = table.whole(|| shown(&table.marking(&state, "me"), &places));
                assert_eq!(found, BTreeSet::from([engine]), "X = {x}, {target}");
            }
        }
    }
}
