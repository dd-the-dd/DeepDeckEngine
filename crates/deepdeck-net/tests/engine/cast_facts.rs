//! What a cast leaves to read, and what it asks of its caster: the mana spent on it (CR 601.2h), and the legendary permanent a
//! legendary sorcery needs (CR 205.4e).

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::marking::marking_key;
use deepdeck_net::sym;
use std::collections::VecDeque;

const TOPH: Printed = (
    "Toph, Greatest Earthbender",
    "Legendary Creature — Human Warrior Ally",
    "{2}{R}{G}",
    "3/3",
    "When Toph enters, earthbend X, where X is the amount of mana spent to cast her.\nLand creatures you control have double strike.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SPHERE: Printed = (
    "Sphere of Resistance",
    "Artifact",
    "{2}",
    "",
    "Spells cost {1} more to cast.",
);
const MEDALLION: Printed = (
    "Ruby Medallion",
    "Artifact",
    "{2}",
    "",
    "Red spells you cast cost {1} less to cast.",
);
const REANIMATE: Printed = (
    "Reanimate",
    "Sorcery",
    "{B}",
    "",
    "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
);
const BLAST: Printed = (
    "Urza's Ruinous Blast",
    "Legendary Sorcery",
    "{4}{W}",
    "",
    "(You may cast a legendary sorcery only if you control a legendary creature or planeswalker.)\nExile all nonland permanents that aren't legendary.",
);
const ISAMARU: Printed = (
    "Isamaru, Hound of Konda",
    "Legendary Creature — Dog",
    "{W}",
    "2/2",
    "",
);
const KARAKAS: Printed = (
    "Karakas",
    "Legendary Land",
    "",
    "",
    "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
);

/// Four of each card, and enough Forests for a library.
fn full(cards: &[Printed]) -> Vec<Printed> {
    let mut deck: Vec<Printed> = cards.iter().flat_map(|c| [*c; 4]).collect();
    deck.extend([FOREST; 20]);
    deck
}
/// My main phase: this pool, hand, graveyard and battlefield; the other player's battlefield.
fn position(pool: &[&str], hand: &[&str], grave: &[&str], mine: &[&str], foes: &[&str]) -> Value {
    let named = |cards: &[&str]| -> Vec<Value> {
        cards.iter().map(|c| json!({"definitionId": c})).collect()
    };
    let there = |cards: &[&str]| -> Vec<Value> { cards.iter().map(|c| at(c, json!({}))).collect() };
    let library = vec![json!({"definitionId": "Forest"}); 15];
    json!({
        "turnNumber": 3,
        "activePlayerId": "me",
        "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "manaPool": pool, "hand": named(hand), "graveyard": named(grave),
             "battlefield": there(mine), "library": library},
            {"playerId": "opponent", "life": 20, "battlefield": there(foes), "library": library},
        ]
    })
}
fn mine(request: &EngineDecisionRequest) -> bool {
    request.player_id == "me" && request.kind == DecisionKind::Priority
}
fn idle(request: &EngineDecisionRequest) -> usize {
    let passes = |o: &LegalAction| o.kind == ActionKind::PassPriority;
    request.options.iter().position(passes).unwrap_or(0)
}

/// What is told of my one Forest: its zones, whether it is a creature, its counters.
fn forest(marking: &Marking) -> Vec<(String, f64)> {
    [
        "bf:me:Forest",
        "tapped:me:Forest",
        "bf:me:Forest+earth",
        "ctr:me:Forest+earth",
        "boost:me:Forest+earth",
        "tough:me:Forest+earth",
        "creatures:me",
    ]
    .map(|place| (place.to_owned(), marking.at(Sym::from(place))))
    .to_vec()
}

/// Toph put onto the battlefield by `card`, in the Engine and in the net: the +1/+1 counters on my Forest, None when it is
/// no creature. Both tell the same of it.
fn bent(deck: &[Printed], position: &Value, card: &str) -> Option<i64> {
    let table = Table::new(&full(deck), &full(&[SPHERE]));
    let mut first = None;
    let (state, _) = table.play(position, |state, request| {
        if !mine(request) {
            return Some(idle(request));
        }
        if first.is_none() {
            first = Some(state.clone());
            let casts = |o: &LegalAction| {
                o.kind == ActionKind::CastSpell
                    && o.card_instance_id
                        .as_ref()
                        .is_some_and(|id| name_of(state, id) == card)
            };
            let cast = request.options.iter().position(casts);
            return Some(cast.unwrap_or_else(|| panic!("{card} may be cast")));
        }
        println!("LOOK asked {:?} stack {}", request.kind, state.stack.len());
        (!state.stack.is_empty()).then(|| idle(request))
    });
    let land = state.players[0]
        .battlefield
        .iter()
        .find(|p| p.definition.name == "Forest")
        .expect("my Forest");
    let counters = land.counters.get("+1/+1").map(|n| i64::from(*n));
    let engine = forest(&table.marking(&state, "me"));
    println!("LOOK {card}: {engine:?} land {:?} stack {} step {:?} pool {:?} left {:?}", land.counters, state.stack.len(), state.step, state.players[0].mana_pool, state.players[0].hand.iter().map(|c| c.definition.name.clone()).collect::<Vec<_>>());
    for permanent in &state.players[0].battlefield { println!("LOOK {} {:?} {:?}", permanent.definition.name, permanent.flags, permanent.counters); }
    for event in state.events.iter().rev().take(30) { println!("LOOK event {} {:?} {}", event.kind, event.card_instance_id, event.detail); }

    // the shortest way of the net to Toph in play, her trigger resolved
    let net = &table.net;
    let start = net.settle(&table.marking(&first.expect("my priority"), "me"));
    let done = |m: &Marking| {
        let toph = |zone: &str| m.at(sym!("{zone}:me:{}", TOPH.0)) > 0.0;
        (toph("bf") || toph("new")) && m.at("earthReq:me".into()) == 0.0
    };
    let mut seen = BTreeSet::new();
    let mut waiting = VecDeque::from([(start, 0)]);
    let found = loop {
        let (marking, depth) = waiting.pop_front().expect("the net puts Toph into play");
        if done(&marking) {
            break marking;
        }
        assert!(depth < 5, "the net does not put Toph into play");
        for t in net.enabled_transitions(&marking) {
            if t.is("pass") || t.is("mana") {
                continue;
            }
            let after = net.settle(&net.fire(&marking, &t));
            if seen.insert(format!("{:?}", marking_key(&after))) {
                waiting.push_back((after, depth + 1));
            }
        }
    };
    assert_eq!(forest(&found), engine, "{card}");
    counters
}

#[test]
fn an_earthbend_counts_the_mana_spent_to_cast_its_source() {
    let deck = [TOPH, SPHERE, MEDALLION, REANIMATE];
    let toph = [TOPH.0];
    let cast =
        |pool: &[&str], mine: &[&str]| bent(&deck, &position(pool, &toph, &[], mine, &[]), TOPH.0);
    assert_eq!(cast(&["R", "G", "G", "G"], &["Forest"]), Some(4));
    // what it cost, not its mana value
    let taxed = ["Forest", "Sphere of Resistance"];
    assert_eq!(cast(&["R", "G", "G", "G", "G"], &taxed), Some(5));
    let reduced = ["Forest", "Ruby Medallion"];
    assert_eq!(cast(&["R", "G", "G"], &reduced), Some(3));
}

#[test]
fn a_source_that_was_not_cast_had_no_mana_spent() {
    // the 0/0 land dies (CR 704.5f) and comes back tapped, a land only
    let deck = [TOPH, REANIMATE];
    let scene = position(&["B"], &["Reanimate"], &[TOPH.0], &["Forest"], &[]);
    assert_eq!(bent(&deck, &scene, "Reanimate"), None);
}

#[test]
fn a_legendary_sorcery_asks_for_a_legendary_creature() {
    let table = Table::new(&full(&[BLAST, BEARS, ISAMARU, KARAKAS]), &full(&[ISAMARU]));
    let pool = ["W", "W", "W", "W", "W", "G"];
    let hand = [BLAST.0, BEARS.0];
    let cases: [(&[&str], &[&str], bool); 5] = [
        (&["Forest"], &[], false),
        (&[BEARS.0], &[], false),
        (&[KARAKAS.0], &[], false),
        (&["Forest"], &[ISAMARU.0], false),
        (&[ISAMARU.0], &[], true),
    ];
    for (here, there, castable) in cases {
        let scene = position(&pool, &hand, &[], here, there);
        let (state, request) =
            table.play(&scene, |_, request| (!mine(request)).then(|| idle(request)));
        let engine = offered(&state, &request);
        let blast = format!("cast {}", BLAST.0);
        assert_eq!(engine.contains(&blast), castable, "{here:?} {there:?}");
        let net = allowed(&table.net, &table.marking(&state, "me"));
        assert_eq!(net, engine, "{here:?} {there:?}");
    }
}
