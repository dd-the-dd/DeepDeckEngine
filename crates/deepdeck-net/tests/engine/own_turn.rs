//! A planeswalker that is a creature during its controller's turn: when it attacks, what its abilities leave, the emblem that
//! makes it larger, and ninjutsu, asked of the Engine and of the net.

use super::granted_mana::paid;
use super::lasting::{has, idle};
use super::whole_cards::ends;
use super::*;
use deepdeck_card_compiler::starting_loyalty_marker;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};

const SHADE: Printed = (
    "Night Shade",
    "Legendary Planeswalker — Shade",
    "{2}{U}{B}",
    "",
    "Ninjutsu {1}{U}{B} ({1}{U}{B}, Return an unblocked attacker you control to hand: Put this card onto the battlefield from your hand tapped and attacking.)\nDuring your turn, as long as Night Shade has one or more loyalty counters on him, he's a 3/4 Ninja creature and has hexproof.\n+1: You get an emblem with \"Ninjas you control get +1/+1.\"\n0: Surveil 2. Then draw a card for each opponent who lost life this turn.\n−2: Tap target creature. Put two stun counters on it.",
);
const NOVICE: Printed = ("Novice", "Creature — Human Ninja", "{1}{B}", "1/1", "");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const BALM: Printed = ("Balm", "Instant", "{0}", "", "You gain 1 life.");
const STING: Printed = (
    "Plain Sting",
    "Sorcery",
    "{0}",
    "",
    "Each opponent loses 1 life.",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const AWAKE: &str = "Night Shade+creature (until opponent)";

fn table() -> Table {
    let mut deck: Vec<Printed> = [SHADE, NOVICE, BEAR, STING, ISLAND, SWAMP]
        .iter()
        .flat_map(|c| [*c; 4])
        .collect();
    deck.extend([BALM; 30]);
    let printed = |card: Printed| {
        let mut made = serde_json::to_value(compiled(card)).expect("a definition");
        let rules = made["rules"].as_array_mut().expect("rules");
        rules.extend(starting_loyalty_marker(card.1, Some("4")));
        serde_json::from_value::<CardDefinition>(made).expect("a definition")
    };
    let deck: Vec<CardDefinition> = deck.into_iter().map(printed).collect();
    Table::of([deck.clone(), deck])
}
fn shade(loyalty: u32) -> Value {
    at(SHADE.0, json!({"counters": {"loyalty": loyalty}}))
}
fn position(step: &str, hand: &[&str], mine: Vec<Value>, foes: Vec<Value>) -> Value {
    let cards = |names: &[&str]| -> Vec<Value> {
        names.iter().map(|n| json!({"definitionId": n})).collect()
    };
    json!({"turnNumber": 5, "activePlayerId": "me", "step": step, "players": [
        {"playerId": "me", "life": 20, "battlefield": mine, "hand": cards(hand), "library": cards(&[BALM.0; 9])},
        {"playerId": "opponent", "life": 20, "battlefield": foes, "library": cards(&[BALM.0; 9])}]})
}
fn mine_now(state: &GameState, request: &EngineDecisionRequest) -> bool {
    request.player_id == "me" && request.kind == DecisionKind::Priority && state.stack.is_empty()
}
/// The option that activates the ability of that rule.
fn ability(request: &EngineDecisionRequest, rule: i64) -> Option<usize> {
    let index = Some(json!(rule));
    request.options.iter().position(|o| {
        o.kind == ActionKind::ActivateAbility
            && o.decisions.get("abilityRuleIndex") == index.as_ref()
    })
}
fn attack_with(state: &GameState, request: &EngineDecisionRequest, name: &str) -> Option<usize> {
    request.options.iter().position(|o| {
        let id = o.card_instance_id.as_ref();
        o.kind == ActionKind::DeclareAttacker && id.is_some_and(|id| name_of(state, id) == name)
    })
}

#[test]
fn nothing_of_it_is_unread() {
    let table = table();
    assert_eq!(table.net.unread.get(&Sym::from(SHADE.0)), None);
}

/// It attacks if it was there as the turn began.
#[test]
fn it_attacks_in_its_own_turn() {
    let table = table();
    for sick in [false, true] {
        let mut walker = shade(4);
        walker["enteredThisTurn"] = json!(sick);
        let start = position(
            "beginningOfCombat",
            &[],
            vec![walker, at(BEAR.0, json!({}))],
            vec![],
        );
        let (state, request) = table.play(&start, |_, request| {
            (request.kind != DecisionKind::Attackers).then(|| idle(request))
        });
        let engine = attack_with(&state, &request, SHADE.0).is_some();
        assert_eq!(engine, !sick);
        let marking = table.marking(&state, "me");
        let moves = table.net.enabled_transitions(&marking);
        let net = moves
            .iter()
            .any(|t| t.is("attack") && t.card == Some(SHADE.0.into()));
        assert_eq!(net, engine, "summoning sick: {sick}");
    }
}

/// Each of its abilities, for each loyalty it may have.
#[test]
fn every_ability_leaves_the_same() {
    let table = table();
    let (awake, boost, tough) = (
        format!("bf:me:{AWAKE}"),
        format!("boost:me:{AWAKE}"),
        format!("tough:me:{AWAKE}"),
    );
    let places = [
        "loyalty:me:Night Shade",
        "bf:me:Night Shade",
        awake.as_str(),
        boost.as_str(),
        tough.as_str(),
        "boost:me:Novice",
        "boost:me:Bear",
        "creatures:me",
        "perms:me",
        "hand:me",
        "gy:me",
        "gy:me:Night Shade",
        "tapped:opponent:Bear",
    ];
    for loyalty in [1, 2, 4] {
        let mine = vec![
            shade(loyalty),
            at(NOVICE.0, json!({})),
            at(BEAR.0, json!({"localId": "my bear"})),
        ];
        let start = position("precombatMain", &[], mine, vec![at(BEAR.0, json!({}))]);
        let (engine, net) = ends(&table, &start, SHADE.0, 0, &places);
        if net != engine {
            for t in table.net().transitions.all().iter().filter(|t| t.id.starts_with("act:me:Night Shade:4")) {
                eprintln!("DEBUG {} in {:?} out {:?} guards {:?}", t.id, t.inputs, t.outputs, t.guards);
            }
        }
        assert_eq!(net, engine, "with {loyalty}");
    }
}

/// "Draw a card for each opponent who lost life this turn."
#[test]
fn a_card_is_drawn_once_life_was_lost() {
    let table = table();
    for lost in [0, 1, 2] {
        let hand = vec![STING.0; lost];
        let start = position("precombatMain", &hand, vec![shade(4)], vec![]);
        let mut cast = 0;
        let mut before = None;
        let (state, _) = table.play(&start, |state, request| {
            if !mine_now(state, request) {
                return Some(idle(request));
            }
            if before.is_some() {
                return None;
            }
            let options = request.options.iter().enumerate();
            if cast < lost {
                cast += 1;
                let mut spells = options.filter(|(_, o)| o.kind == ActionKind::CastSpell);
                return Some(spells.next().expect("the spell").0);
            }
            before = Some(table.marking(state, "me"));
            Some(ability(request, 3).expect("its second ability"))
        });
        let places = ["loyalty:me:Night Shade", "hand:me", "life:opponent"];
        let engine = held(&table.marking(&state, "me"), &places);
        let before = before.expect("my priority");
        let moves = table.net.enabled_transitions(&before);
        let second = format!("act:me:{}:3", SHADE.0);
        let act = moves.iter().find(|t| t.id.starts_with(&second));
        let after = table
            .net
            .resolve_held(&table.net.fire(&before, act.expect("the ability")));
        let net = outcomes(&table.net, &after, "phase:me:main1", |m| held(m, &places));
        assert_eq!(net, BTreeSet::from([engine]), "{lost} lost");
    }
}

/// The emblem is still read while the card is no creature, and it is a creature again in its controller's next turn.
#[test]
fn an_emblem_lasts() {
    let table = table();
    let start = position("precombatMain", &[], vec![shade(4)], vec![]);
    let (mut used, mut seen) = (false, vec![]);
    table.play_turns(&start, 3, |state, request| {
        if !used && mine_now(state, request) {
            used = true;
            return ability(request, 2);
        }
        let marking = table.marking(state, "me");
        if used && state.stack.is_empty() {
            let awake = marking.at(sym!("bf:me:{AWAKE}"));
            assert_eq!(
                awake > 0.0,
                state.active_player == 0,
                "turn {}",
                state.turn_number
            );
            assert_eq!(marking.at(sym!("boost:me:{AWAKE}")), 1.0);
            assert_eq!(marking.at(sym!("tough:me:{AWAKE}")), 1.0);
            assert_eq!(marking.at(sym!("boost:me:Novice")), 1.0);
            assert_eq!(marking.at(sym!("boost:me:Bear")), 0.0);
            seen.push(state.turn_number);
        }
        Some(idle(request))
    });
    assert!(seen.contains(&5) && seen.contains(&7), "{seen:?}");
}

/// Ninjutsu: the Bear nobody blocks goes back to the hand, the card attacks in its place.
#[test]
fn it_takes_the_place_of_an_attacker() {
    let table = table();
    let lands = [ISLAND.0, SWAMP.0, SWAMP.0].into_iter().enumerate();
    let mut mine: Vec<Value> = lands
        .map(|(n, land)| at(land, json!({"localId": format!("land {n}")})))
        .collect();
    mine.push(at(BEAR.0, json!({})));
    let start = position("beginningOfCombat", &[SHADE.0], mine, vec![]);
    let mut attacked = false;
    let mut before = None;
    let (state, _) = table.play(&start, |state, request| {
        if request.kind == DecisionKind::Attackers && !attacked {
            attacked = true;
            return attack_with(state, request, BEAR.0);
        }
        if state.step == GameStep::DeclareBlockers && before.is_none() && mine_now(state, request) {
            before = Some(table.marking(state, "me"));
            assert!(has(&offered(state, request), "activate Night Shade"));
            let ninjutsu = |o: &LegalAction| o.kind == ActionKind::ActivateAbility;
            return request.options.iter().position(ninjutsu);
        }
        (state.step != GameStep::PostcombatMain).then(|| idle(request))
    });
    let before = before.expect("the declare blockers step");
    assert!(has(&paid(&table.net, &before), "activate Night Shade"));
    let places = [
        "life:opponent",
        "loyalty:me:Night Shade",
        "creatures:me",
        "perms:me",
        "hand:me",
        "hand:me:Bear",
        "hand:me:Night Shade",
    ];
    let engine = held(&table.marking(&state, "me"), &places);
    assert!(
        engine.contains(&"life:opponent=17".to_string()),
        "{engine:?}"
    );
    // its lands tapped, then the ability
    let mut marking = before;
    for _ in 0..3 {
        let moves = table.net.enabled_transitions(&marking);
        let tap = moves.iter().find(|t| t.is("mana"));
        marking = table.net.fire(&marking, tap.expect("a land"));
    }
    let moves = table.net.enabled_transitions(&marking);
    let act = moves.iter().find(|t| t.is("activate")).expect("ninjutsu");
    let after = table.net.resolve_held(&table.net.fire(&marking, act));
    let net = outcomes(&table.net, &after, "phase:me:main2", |m| held(m, &places));
    assert_eq!(net, BTreeSet::from([engine]));
}
