//! Two creatures of one card, one of them given protection: each has its own size, in the Engine and in the net.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::kinds::lineage;
use deepdeck_net::sym;

const GIVER: Printed = (
    "Giver of Runes",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
);
const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");

/// The size of each of my Bears by its state, as the net reads the Engine's position: (protected, power, toughness).
fn sizes(table: &Table, state: &GameState) -> Vec<(bool, f64, f64)> {
    table.whole(|| {
        let (net, marking) = (table.net(), table.marking(state, "me"));
        // (the compact net has one kind for every protection given, and names the places by the one it has)
        let shown = |kind: &str| kind.replace("protection:*", "protection:W");
        let held = |zone: &str, kind: &str| marking.at(sym!("{zone}:me:{}", shown(kind)));
        let there = net.kinds.iter().filter(|((q, kind), _)| {
            *q == *"me" && kind.contains(BEAR.0) && held("bf", kind.as_str()) > 0.0
        });
        let read = there.map(|((_, kind), info)| {
            let bonus = |zones: [&str; 2]| -> f64 {
                let line = lineage(*kind, info).into_iter();
                line.map(|k| held(zones[0], k.as_str()) + held(zones[1], k.as_str()))
                    .sum()
            };
            let protected = kind.contains("protection:");
            let power = info.power + bonus(["boost", "boostEot"]);
            (
                protected,
                power,
                info.toughness + bonus(["tough", "toughEot"]),
            )
        });
        let mut read: Vec<_> = read.collect();
        read.sort_by_key(|(protected, _, _)| *protected);
        read
    })
}

/// A +1/+1 counter on a Bear makes only that Bear bigger, not another one given protection from white.
#[test]
fn a_counter_on_a_creature_is_not_on_a_like_one_with_protection() {
    let mut wrong = vec![];
    for form in [Form::Agent, Form::Compact] {
        let four = |cards: &[Printed]| -> Vec<Printed> {
            cards.iter().flat_map(|card| [*card; 4]).collect()
        };
        let table = Table::formed(form, &four(&[GIVER, BEAR]), &four(&[BEAR]));
        let mine = vec![
            at(
                BEAR.0,
                json!({"localId": "Bear 1", "counters": {"+1/+1": 1}}),
            ),
            at(BEAR.0, json!({"localId": "Bear 2"})),
            at(GIVER.0, json!({})),
        ];
        let place = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 20, "battlefield": mine},
            {"playerId": "opponent", "life": 20}]});
        let mut given = false;
        let (state, _) = table.play(&place, |state, request| {
            let options = &request.options;
            if request.player_id == "me"
                && request.kind == DecisionKind::Priority
                && state.stack.is_empty()
            {
                if given {
                    return None;
                }
                given = true;
                // (the last Bear listed is the one without a counter)
                let grant = options.iter().rposition(|o| {
                    o.kind == ActionKind::ActivateAbility
                        && targeted(state, o).iter().any(|t| t == BEAR.0)
                });
                return Some(grant.expect("Giver can give"));
            }
            let pass = options
                .iter()
                .position(|o| o.kind == ActionKind::PassPriority);
            let white = options.iter().position(|o| {
                o.label.to_lowercase().contains("white")
                    || o.decisions
                        .values()
                        .any(|v| v.to_string().contains("white"))
            });
            Some(pass.or(white).unwrap_or(0))
        });
        let stats = GameEngine::calculated_permanent_stats(&state);
        let bears = state.players[0].battlefield.iter();
        let engine: Vec<_> = bears
            .filter(|card| card.definition.name == BEAR.0)
            .map(|card| {
                let size = &stats[&card.instance_id];
                (size.current_power, size.current_toughness)
            })
            .collect();
        println!("LIKE|{form:?}|Engine {engine:?}");
        assert_eq!(
            format!("{engine:?}"),
            "[(Some(3), Some(3)), (Some(2), Some(2))]",
            "the Engine's sizes"
        );
        let read = sizes(&table, &state);
        println!("LIKE|{form:?}|net {read:?}");
        if read != [(false, 3.0, 3.0), (true, 2.0, 2.0)] {
            wrong.push(format!("{form:?}: {read:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
