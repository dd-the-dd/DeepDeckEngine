//! An activated ability on the stack: what its cost took stays paid when it is countered, and a search that resolves can find
//! a card. The Engine plays it, and the tree must reach the position the Engine reaches.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::agent::stack::read_stack;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::search::step::Step;
use deepdeck_agent_v5::search::turn_tree::{Objet, TurnTree};
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::{Live, Marking, Sym};
use serde_json::{Value, json};
use std::rc::Rc;

const STIFLE: Printed = (
    "Stifle",
    "Instant",
    "{U}",
    "",
    "Counter target activated or triggered ability. (Mana abilities can't be targeted.)",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const HEATH: Printed = (
    "Windswept Heath",
    "Land",
    "",
    "",
    "{T}, Pay 1 life, Sacrifice Windswept Heath: Search your library for a Forest or Plains card, put it onto the battlefield, then shuffle.",
);
const FANATIC: Printed = (
    "Mogg Fanatic",
    "Creature — Goblin",
    "{R}",
    "1/1",
    "Sacrifice Mogg Fanatic: It deals 1 damage to any target.",
);
const SORCERER: Printed = (
    "Prodigal Sorcerer",
    "Creature — Human Wizard",
    "{2}{U}",
    "1/1",
    "{T}: Prodigal Sorcerer deals 1 damage to any target.",
);
const IMP: Printed = (
    "Putrid Imp",
    "Creature — Zombie Imp",
    "{B}",
    "1/1",
    "Discard a card: Putrid Imp gains flying until end of turn.",
);
const EATER: Printed = (
    "Grave Eater",
    "Creature — Lhurgoyf",
    "{B}",
    "1/1",
    "Exile a card from your graveyard: Grave Eater gets +1/+1 until end of turn.",
);
const PITCHER: Printed = (
    "Hand Pitcher",
    "Creature — Zombie",
    "{B}",
    "1/1",
    "Exile a card from your hand: Hand Pitcher gets +1/+1 until end of turn.",
);
const DIGGER: Printed = (
    "Twin Digger",
    "Creature — Zombie",
    "{B}",
    "1/1",
    "{T}, Exile two cards from your graveyard: Draw a card.",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
/// What it does changes with its target: no part of that is its cost.
const GROWER: Printed = (
    "Grove Speaker",
    "Legendary Planeswalker — Grove",
    "{2}{G}",
    "3",
    "+1: Put three +1/+1 counters on target creature.",
);
/// The sacrifice is done as the ability resolves.
const HURLER: Printed = (
    "Beast Hurler",
    "Legendary Planeswalker — Hurler",
    "{2}{R}",
    "3",
    "−2: Sacrifice a creature. When you do, Beast Hurler deals X damage to any target, where X is that creature's power.",
);
const CREEPER: Printed = (
    "Crypt Creeper",
    "Creature — Zombie",
    "{1}{B}",
    "2/1",
    "Sacrifice Crypt Creeper: Exile target card from a graveyard.",
);

const SCROLL: Printed = (
    "Worn Scroll",
    "Artifact",
    "{1}",
    "",
    "{T}, Sacrifice Worn Scroll: Draw a card.",
);
const ACOLYTE: Printed = (
    "Patient Acolyte",
    "Creature — Human Cleric",
    "{1}",
    "1/1",
    "{T}, Sacrifice Patient Acolyte: Draw a card.",
);

/// `active` has the card and a Bear, two Forests in hand (one is left to play) and two in the graveyard; `other` holds a
/// Stifle.
fn position(active: &str, card: Printed) -> Value {
    let one = |c: Printed| vec![at(c.0, json!({}))];
    let source = if card.1.contains("Planeswalker") {
        at(card.0, json!({"counters": {"loyalty": 3}}))
    } else {
        at(card.0, json!({}))
    };
    let spare = |c: Printed| vec![at(c.0, json!({})); 12];
    let other = if active == "me" { "opponent" } else { "me" };
    json!({
        "turnNumber": 5, "activePlayerId": active, "step": "precombatMain",
        "players": [
            {"playerId": active, "life": 12, "battlefield": vec![source, at(BEAR.0, json!({}))], "hand": vec![at(FOREST.0, json!({})); 2],
             "graveyard": vec![at(FOREST.0, json!({})); 2], "library": spare(FOREST)},
            {"playerId": other, "life": 20, "battlefield": one(ISLAND), "hand": one(STIFLE), "library": spare(ISLAND)},
        ],
    })
}

/// Everything the active player has in the marking, by place.
fn owned(net: &Live, m: &Marking, player: &str) -> Vec<(Sym, f64)> {
    let zones = [
        "hand",
        "gy",
        "exile",
        "lib",
        "perms",
        "lands",
        "creatures",
        "artifacts",
        "bf",
        "tapped",
        "new",
        "loyalty",
        "ctr",
        "drawReq",
    ];
    let other = if player == "me" { "opponent" } else { "me" };
    let mut all: Vec<(Sym, f64)> = net
        .places
        .keys()
        .filter(|p| {
            let mut parts = p.as_str().split(':');
            parts.next().is_some_and(|z| zones.contains(&z)) && parts.next() == Some(player)
        })
        .map(|p| (*p, m.at(*p)))
        .filter(|(_, n)| *n != 0.0)
        .collect();
    // (a position read anew starts from the life it has)
    for (name, player) in [("life", player), ("life of the other", other)] {
        let life = |zone: &str| m.at(Sym::from(format!("{zone}:{player}")));
        let left = life("startLife") + life("lifeGained") - life("lifeLost");
        all.push((Sym::new(name), left));
    }
    all.sort_by_key(|(p, _)| *p);
    all
}

/// The cards the cost asks to exile are chosen.
fn asked_done(net: &Live, mut m: Marking) -> Vec<(Sym, f64)> {
    while m.at(Sym::new("delveReq:me")) > 0.0 {
        let moves = net.transitions.values();
        m = moves
            .filter(|t| t.is("delve") && t.of("me"))
            .find_map(|t| net.try_fire(&m, t))
            .expect("a card is there to exile");
    }
    owned(net, &m, "me")
}

fn unnamed(mut all: Vec<(Sym, f64)>) -> Vec<(Sym, f64)> {
    all.retain(|(p, _)| !p.starts_with("gy:me:"));
    all
}

struct Seen {
    net: Rc<Live>,
    agent: TreeAgent,
}

impl Seen {
    fn new(cards: &Match) -> Self {
        Self {
            net: cards.net(),
            agent: cards.agent(),
        }
    }
    fn tree(&self) -> Rc<TurnTree> {
        let seat = self.agent.planner.tables(&self.net);
        TurnTree::new(
            &Rc::new(WinShare::new(seat, None, Rc::new(|| 0.0))),
            &[],
            &[],
        )
    }
    fn marking(&self, state: &GameState, request: &EngineDecisionRequest) -> Marking {
        // (as I see it, whoever is asked)
        let mut request = request.clone();
        request.player_id = "me".into();
        let decision: Decision = asked(state, &request);
        self.agent.planner.marking(&self.net, &decision)
    }
}

/// Plays the ability of `card` as `active`, which the other counters or lets resolve; `look` sees the priorities before it,
/// with it on the stack, and the first one after.
fn play(
    cards: &Match,
    active: &str,
    card: Printed,
    counters: bool,
    mut look: impl FnMut(&str, &GameState, &EngineDecisionRequest),
) {
    let (mut activated, mut over) = (false, false);
    cards.play(&position(active, card), |state, request| {
        let find = |words: &[&str]| {
            request
                .options
                .iter()
                .position(|o| words.iter().all(|w| o.label.contains(w)))
        };
        if request.kind != DecisionKind::Priority {
            return Some(find(&[FOREST.0]).unwrap_or(0)); // (the card discarded or found, not "nothing")
        }
        let waits = !state.stack.is_empty();
        look(
            match (activated, waits) {
                (false, _) => "before",
                (_, true) => "waiting",
                _ => "after",
            },
            state,
            request,
        );
        over |= activated && !waits;
        if over {
            return None;
        }
        if request.player_id == active {
            if !activated {
                activated = true;
                let word = card.0;
                let taken = request.options.iter().position(|o| {
                    o.label.contains(word) && !o.label.to_lowercase().starts_with("pass")
                });
                let labels: Vec<&String> = request.options.iter().map(|o| &o.label).collect();
                return Some(taken.unwrap_or_else(|| panic!("{word}: {labels:?}")));
            }
        } else if counters && state.stack.len() == 1 && activated {
            if let Some(cast) = find(&["Stifle"]) {
                return Some(cast);
            }
        }
        Some(nothing(request))
    });
    assert!(over, "{}: the ability was not played", card.0);
}

#[test]
fn a_countered_ability_has_paid_its_cost() {
    let mut wrong: Vec<String> = vec![];
    for card in [
        HEATH, FANATIC, SORCERER, IMP, CREEPER, SCROLL, ACOLYTE, EATER, PITCHER, DIGGER, GROWER,
        HURLER,
    ] {
        let cards = Match::new(&[card, FOREST, BEAR], &[STIFLE, ISLAND]);
        let here = Seen::new(&cards);
        let (mut before, mut after) = (None, None);
        play(&cards, "me", card, true, |when, state, request| {
            let m = here.marking(state, request);
            match when {
                "before" => before = Some(m),
                "after" => {
                    assert!(
                        state.players[1].hand.is_empty(),
                        "{}: Stifle was not cast",
                        card.0
                    );
                    after = Some(m);
                }
                _ => {}
            }
        });
        let (before, after) = (before.expect("asked"), after.expect("asked"));
        let (tree, wanted) = (here.tree(), owned(&here.net, &after, "me"));
        let mut read = 0;
        let ways: Vec<Vec<(Sym, f64)>> = here
            .net
            .transitions
            .values()
            .filter(|t| t.is("activate") && t.of("me") && t.card.is_some_and(|c| c == *card.0))
            .filter(|t| here.net.enabled(&before, t))
            .filter_map(|t| {
                read += 1;
                assert!(t.paid.is_some(), "{} says its cost", t.id);
                let (paid, object) = tree.paye(&before, &[Step::new(t.id)])?;
                Some(asked_done(&here.net, tree.contre(&paid, &object)))
            })
            .collect();
        // (a card of a graveyard that nothing reads by its name keeps it there: how many there are is what counts)
        let asks = here.net.places.contains_key(&Sym::new("delveReq:me"));
        let kept = |all: Vec<(Sym, f64)>| if asks { unnamed(all) } else { all };
        let (wanted, ways) = (kept(wanted), ways.into_iter().map(kept));
        let ways: Vec<_> = ways.collect();
        assert!(read > 0, "{}: the net has the ability", card.0);
        assert_eq!(ways.len(), read, "{}: each way is paid", card.0);
        if let Some(way) = ways.iter().find(|way| **way != wanted) {
            wrong.push(format!("{}: read {way:?}, Engine {wanted:?}", card.0));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_search_on_the_stack_can_find_its_land() {
    // (their list has Plains too, but none is left: which land is found is known as the ability resolves)
    let cards = Match::new(&[STIFLE, ISLAND], &[HEATH, FOREST, PLAINS, BEAR]);
    let here = Seen::new(&cards);
    let (mut reached, mut after) = (None, None);
    play(&cards, "opponent", HEATH, false, |when, state, request| {
        let m = here.marking(state, request);
        if when == "after" {
            after = Some(m);
        } else if when == "waiting" && request.player_id == "me" {
            let decision = asked(state, request);
            let tree = here.tree();
            // (their list is not known as the stack is read: no card of the library has its name yet)
            let unknown = [FOREST.0, PLAINS.0, HEATH.0, BEAR.0]
                .iter()
                .fold(m, |m, c| {
                    m.with(Sym::from(format!("lib:opponent:{c}")), 0.0)
                });
            let root = Rc::new(unknown.clone());
            let objects = read_stack(&tree, &root, &decision.game.raw, decision.player_id)
                .expect("it is read");
            assert_eq!(objects.len(), 1);
            // (what the deal of a library gives: every card left in it is a Forest)
            let dealt = unknown.with(Sym::new("lib:opponent:Forest"), 12.0);
            // each way it may resolve: which one its player takes is a matter of value, not of what is read
            let ways: Vec<Marking> = match &*objects[0].obj {
                Objet::Choix(ways) => ways
                    .iter()
                    .map(|(t, b)| tree.resout(&dealt, &Objet::Effet(t.clone(), b.clone())))
                    .collect(),
                one => vec![tree.resout(&dealt, one)],
            };
            reached = Some(ways);
        }
    });
    let (reached, after) = (reached.expect("asked"), after.expect("asked"));
    let known = |m: &Marking| -> Vec<(Sym, f64)> {
        let mut all = owned(&here.net, m, "opponent");
        all.retain(|(p, _)| !p.starts_with("hand:") && !p.starts_with("lib:"));
        all
    };
    assert_eq!(after.at(Sym::new("bf:opponent:Forest")), 1.0, "it is found");
    let ways: Vec<_> = reached.iter().map(known).collect();
    assert!(
        ways.contains(&known(&after)),
        "{:?} is not one of {ways:?}",
        known(&after)
    );
}

#[test]
fn dump_size() {
    // an invented pair of the usual size: 20 names on my side (8 creatures), 20 on theirs (8 creatures)
    let named = |k: usize| -> &'static str { Box::leak(format!("Filler {}", ["Ash","Bay","Cob","Dun","Elm","Fen","Gum","Hay","Ivy","Jay","Kay","Lar","May","Nut","Oak","Pea","Rue","Sod"][k]).into_boxed_str()) };
    let other = |k: usize| -> &'static str { Box::leak(format!("Other {}", ["Ash","Bay","Cob","Dun","Elm","Fen","Gum","Hay","Ivy","Jay","Kay","Lar","May","Nut","Oak","Pea","Rue","Sod"][k]).into_boxed_str()) };
    let filler = |name: &'static str, k: usize| -> Printed {
        if k < 8 { (name, "Creature — Bear", "{1}{G}", "2/2", "") } else { (name, "Sorcery", "{1}{G}", "", "You gain 2 life.") }
    };
    for text in ["{R}, {T}: Test Mage deals 2 damage to any target.",
                 "{R}, {T}, Exile a card from your graveyard: Test Mage deals 2 damage to any target.",
                 "{R}, {T}, Exile two cards from your graveyard: Test Mage deals 2 damage to any target."] {
        let mage: Printed = ("Test Mage", "Creature — Human Wizard", "{R}", "1/1", text);
        let mut mine = vec![mage, FOREST];
        mine.extend((0..18).map(|k| filler(named(k), k)));
        let mut theirs = vec![ISLAND, STIFLE];
        theirs.extend((0..18).map(|k| filler(other(k), k)));
        let cards = Match::new(&mine, &theirs);
        let began = std::time::Instant::now();
        let net = cards.net();
        let own = net.transitions.values().filter(|t| t.is("activate") && t.card.is_some_and(|c| c == *"Test Mage")).count();
        println!("DUMP {text} | moves {} | hers {own} | {:.2} s", net.transitions.values().count(), began.elapsed().as_secs_f64());
    }
}
