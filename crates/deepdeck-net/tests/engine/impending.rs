//! Impending (CR 702.176): the card cast for that cost is no creature while it has time counters. It loses one at each of its
//! controller's end steps, and is the creature once the last is gone.

use super::*;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};
use deepdeck_net::cards::readers::card_called;

const OVERLORD: Printed = (
    "Overlord of the Balemurk",
    "Enchantment Creature — Avatar Horror",
    "{3}{B}{B}",
    "5/5",
    "Impending 5—{1}{B} (If you cast this spell for its impending cost, it enters with five time counters and isn't a creature until the last is removed. At the beginning of your end step, remove a time counter from it.)\nWhenever this permanent enters or attacks, mill four cards, then you may return a non-Avatar creature card or a planeswalker card from your graveyard to your hand.",
);
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const NAME: &str = "Overlord of the Balemurk";

fn table() -> Table {
    let mut mine = vec![OVERLORD, BEARS];
    mine.extend([SWAMP; 24]);
    Table::new(&mine, &[SWAMP; 24])
}

fn position(mana: usize) -> Value {
    let library = |n: usize| vec![json!({"definitionId": "Swamp"}); n];
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": vec!["B"; mana], "hand": [{"definitionId": NAME}],
         "battlefield": [at("Grizzly Bears", json!({}))], "library": library(20)},
        {"playerId": "opponent", "life": 20, "library": library(20)},
    ]})
}

fn casts(request: &EngineDecisionRequest, impending: bool) -> Option<usize> {
    request.options.iter().position(|o| {
        o.kind == ActionKind::CastSpell
            && (o.decisions.get("useImpending") == Some(&json!(true))) == impending
    })
}

/// Goes on without doing anything.
fn idle(request: &EngineDecisionRequest) -> usize {
    let quiet = [
        ActionKind::PassPriority,
        ActionKind::FinishAttackers,
        ActionKind::FinishBlockers,
    ];
    let found = request.options.iter().position(|o| quiet.contains(&o.kind));
    found.unwrap_or(request.options.len() - 1)
}

/// Where the card is, in a marking.
fn places(marking: &Marking) -> Vec<String> {
    let mut found: Vec<String> = marking
        .iter()
        .filter(|(p, v)| *v != 0.0 && p.contains(NAME) && !p.starts_with("libLeft"))
        .filter(|(p, _)| {
            ["bf:", "tapped:", "new:", "hand:", "gy:"]
                .iter()
                .any(|z| p.starts_with(z))
        })
        .map(|(p, v)| format!("{p}={v}"))
        .chain(["creatures:me", "perms:me"].map(|p| format!("{p}={}", marking.at(p.into()))))
        .collect();
    found.sort();
    found
}

#[test]
fn it_is_offered_for_each_cost_as_the_engine_offers_it() {
    let table = table();
    assert_eq!(
        table.net.unclassified.get(&Sym::from("keyword:impending")),
        None
    );
    for mana in [1, 2, 4, 5] {
        let (state, request) = table.play(&position(mana), |_, _| None);
        let marking = table.marking(&state, "me");
        let net = |waiting: bool| {
            table.net.enabled_transitions(&marking).iter().any(|t| {
                t.is("cast")
                    && t.card
                        .is_some_and(|c| c.starts_with(NAME) && c.contains("impending") == waiting)
            })
        };
        for impending in [true, false] {
            assert_eq!(
                net(impending),
                casts(&request, impending).is_some(),
                "{mana} mana, impending {impending}: {:#?}",
                lacking(&table.net, &marking, &format!("cast:me:{NAME}"))
            );
        }
    }
}

#[test]
fn it_attacks_only_once_its_last_time_counter_is_gone() {
    let table = table();
    let mut cast = false;
    let mut turns = vec![];
    let mut reads = vec![];
    let mut start = position(2);
    let field = start["players"][0]["battlefield"].as_array_mut();
    // (its mana: the Engine asks me in every step)
    field.expect("cards").push(at("Swamp", json!({})));
    let _ = table.play_turns(&start, 13, |state, request| {
        if request.player_id != "me" {
            return Some(idle(request));
        }
        if let Some(way) = casts(request, true).filter(|_| !cast) {
            cast = true;
            return Some(way);
        }
        if request.kind == DecisionKind::Attackers {
            let offered = request.options.iter().any(|o| {
                o.attacker_id
                    .as_ref()
                    .or(o.card_instance_id.as_ref())
                    .is_some_and(|id| name_of(state, id) == NAME)
            });
            let marking = table.marking(state, "me");
            let net = table
                .net
                .enabled_transitions(&marking)
                .iter()
                .any(|t| t.is("attack") && t.card.is_some_and(|c| c.starts_with(NAME)));
            turns.push((state.turn_number, offered, net));
        }
        if request.kind == DecisionKind::Priority && state.stack.is_empty() {
            reads.push((
                state.turn_number,
                state.step.clone(),
                table.marking(state, "me"),
            ));
        }
        Some(idle(request))
    });
    assert!(
        turns.iter().any(|(_, offered, _)| !offered)
            && turns.iter().any(|(_, offered, _)| *offered),
        "{turns:?}"
    );
    for (turn, offered, net) in &turns {
        assert_eq!(offered, net, "turn {turn}: {turns:?}");
    }
    // the net's own way: from each of my second mains to my end step
    let mut ends = 0;
    for pair in reads.windows(2) {
        let ((turn, from, before), (then, to, after)) = (&pair[0], &pair[1]);
        // (I started on turn 3: the odd ones are mine)
        if turn % 2 == 0
            || (turn, from, to) != (then, &GameStep::PostcombatMain, &GameStep::EndStep)
        {
            continue;
        }
        let pass = table.net.transitions.need("pass:me:main2".into());
        let gone = table.net.settle(&table.net.fire(before, &pass));
        assert_eq!(places(&gone), places(after), "turn {turn}");
        ends += 1;
    }
    assert!(ends >= 5, "{ends} end steps");
}

#[test]
fn it_enters_with_its_counters_and_no_creature() {
    let table = table();
    let (before, _) = table.play(&position(2), |_, _| None);
    let start = table.marking(&before, "me");
    let mut cast = false;
    let (after, _) = table.play(&position(2), |state, request| {
        if let Some(way) = casts(request, true).filter(|_| !cast) {
            cast = true;
            return Some(way);
        }
        let done = cast && request.kind == DecisionKind::Priority && request.player_id == "me";
        (!done || !state.stack.is_empty()).then(|| idle(request))
    });
    let ways: Vec<_> = table.net.enabled_transitions(&start);
    let mut found = vec![];
    for t in ways
        .iter()
        .filter(|t| t.is("cast") && t.card.is_some_and(|c| c.contains("impending")))
    {
        found.push(places(&table.net.settle(&table.net.fire(&start, t))));
    }
    let read = places(&table.marking(&after, "me"));
    assert!(
        !found.is_empty() && found.iter().all(|way| *way == read),
        "the net {found:?}, the Engine {read:?}: {:#?}",
        lacking(&table.net, &start, &format!("cast:me:{NAME}"))
    );
}

#[test]
fn a_removal_spell_takes_it_for_what_it_is() {
    const MURDER: Printed = (
        "Murder",
        "Instant",
        "{1}{B}{B}",
        "",
        "Destroy target creature.",
    );
    const DEMYSTIFY: Printed = (
        "Demystify",
        "Instant",
        "{W}",
        "",
        "Destroy target enchantment.",
    );
    let mut mine = vec![OVERLORD, BEARS, MURDER, DEMYSTIFY];
    mine.extend([SWAMP; 24]);
    let table = Table::new(&mine, &[SWAMP; 24]);
    let mut scene = position(5);
    scene["players"][0]["manaPool"] = json!(["B", "B", "B", "B", "B", "W"]);
    scene["players"][0]["hand"] = json!([
        {"definitionId": NAME}, {"definitionId": "Murder"}, {"definitionId": "Demystify"}
    ]);
    let mut cast = false;
    let (state, request) = table.play(&scene, |state, request| {
        if let Some(way) = casts(request, true).filter(|_| !cast) {
            cast = true;
            return Some(way);
        }
        let done = cast && request.kind == DecisionKind::Priority && request.player_id == "me";
        (!done || !state.stack.is_empty()).then(|| idle(request))
    });
    let marking = table.marking(&state, "me");
    let moves = table.net.enabled_transitions(&marking);
    for (spell, aims) in [("Murder", "Grizzly Bears"), ("Demystify", NAME)] {
        let engine: BTreeSet<String> = request
            .options
            .iter()
            .filter(|o| {
                o.card_instance_id
                    .as_ref()
                    .is_some_and(|id| name_of(&state, id) == spell)
            })
            .flat_map(|o| targeted(&state, o))
            .collect();
        assert_eq!(engine, [aims.to_owned()].into(), "{spell} in the Engine");
        let net: BTreeSet<String> = moves
            .iter()
            .filter(|t| t.is("cast") && t.card == Some(spell.into()))
            .map(|t| card_called(t.told("target").text()).to_owned())
            .collect();
        assert_eq!(net, engine, "{spell}");
    }
}
