//! The Engine shows what one card offers at a time (`Decision::open`): the answer is always one it offers when it is given.

use crate::whole::{agent, card, counted, creature, mountain, none, position};
use deepdeck_agent_v5::agent::decision::{Action, Decision, Table};
use deepdeck_net::{Ir, Sym, ir};
use std::cell::RefCell;
use std::rc::Rc;

/// The Engine: what each card offers, and what it shows now.
struct Engine {
    offers: Vec<(&'static str, Vec<Ir>)>,
    shows: RefCell<Ir>,
    opened: RefCell<Vec<String>>,
}

fn pass() -> Ir {
    ir!({"id": "pass", "kind": "passPriority", "label": "Pass priority"})
}

fn cast(id: &str, name: &str) -> Ir {
    ir!({"id": format!("cast:hand:{id}:0:0:0"), "kind": "castSpell", "label": format!("Cast {name} from hand"), "cardInstanceId": id})
}

impl Engine {
    fn new(offers: Vec<(&'static str, Vec<Ir>)>) -> Rc<Self> {
        let first = ir!({"id": "priority:2:0:0", "kind": "priority", "playerId": "p1", "optionsDeferred": true,
                         "options": Ir::list([pass()])});
        Rc::new(Self {
            offers,
            shows: RefCell::new(first),
            opened: RefCell::default(),
        })
    }
    fn asks(self: &Rc<Self>, observation: Ir) -> Decision {
        let raw = self.shows.borrow().clone();
        Decision::new(
            "priority:2:0:0".into(),
            "p1".into(),
            raw,
            observation,
            Some(self.clone()),
        )
    }
    /// Whether this answer is one of what is shown now.
    fn takes(&self, answer: &Ir) -> bool {
        self.shows
            .borrow()
            .get("options")
            .items()
            .iter()
            .any(|o| o.get("id") == answer.get("actionId"))
    }
}

impl Table for Engine {
    fn fallback(&self, decision: &Decision) -> Ir {
        panic!("Playbook v2 was asked: {}", decision.kind())
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, proposal: &Ir) -> Ir {
        let id = proposal.get("cardInstanceId").py_str();
        let own = self.offers.iter().find(|(card, _)| *card == id);
        let options = [pass()]
            .into_iter()
            .chain(own.into_iter().flat_map(|(_, offers)| offers.clone()));
        let next = self
            .shows
            .borrow()
            .with("options", Ir::list(options.collect::<Vec<Ir>>()))
            .with("openedCardInstanceId", id.as_str());
        self.opened.borrow_mut().push(id);
        *self.shows.borrow_mut() = next.clone();
        next
    }
}

#[test]
fn a_card_opened_since_is_opened_again() {
    let engine = Engine::new(vec![
        ("a", vec![cast("a", "Ant")]),
        ("b", vec![cast("b", "Bee")]),
        ("c", vec![]),
    ]);
    let decision = engine.asks(position("precombatMain", 20, vec![], vec![], vec![], &[]));
    assert!(decision.open("a".into(), None));
    let chosen: Vec<Action> = decision.actions_of("castSpell");
    let before = decision.replaced();
    decision.open("b".into(), None);
    decision.open("c".into(), None);
    assert_ne!(decision.replaced(), before);
    assert!(decision.actions_of("castSpell").is_empty());
    assert_eq!(decision.still_offered(&chosen), chosen);
    assert!(engine.takes(&decision.choose(&chosen[0])));
    // what is offered no more is not given back
    let gone = Action(cast("a", "Ant").with("id", "cast:hand:a:9:9:9"));
    assert!(decision.still_offered(&[gone]).is_empty());
}

/// The Engine, when it refuses all it is asked but the Ant.
struct Refuses(Rc<Engine>);

impl Table for Refuses {
    fn fallback(&self, decision: &Decision) -> Ir {
        self.0.fallback(decision)
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, proposal: &Ir) -> Ir {
        let next = self.0.propose(proposal);
        if *next.get("openedCardInstanceId") == *"a" {
            return next;
        }
        let refused = self.0.asks(Ir::empty()).raw();
        refused
            .with("openedCardInstanceId", Ir::Null)
            .with("refusal", "noLegalAction")
    }
}

#[test]
fn a_refused_opening_is_asked_once() {
    let engine = Engine::new(vec![("a", vec![cast("a", "Ant")])]);
    let first = engine.shows.borrow().clone();
    let there = position("precombatMain", 20, vec![], vec![], vec![], &[]);
    let table = Rc::new(Refuses(engine.clone()));
    let asks = || {
        Decision::new(
            "priority:2:0:0".into(),
            "p1".into(),
            first.clone(),
            there.clone(),
            Some(table.clone()),
        )
    };
    let decision = asks();
    let x = |n: i64| ir!({"decisions": ir!({"xValue": n})});
    for _ in 0..5 {
        assert!(!decision.open("b".into(), Some(&x(3))));
        assert!(decision.refusal().is_some());
        assert!(!decision.open("b".into(), Some(&x(2))));
        // (what is offered is asked each time: the Engine must show it when it is taken)
        assert!(decision.open("a".into(), None));
        assert_eq!(decision.actions_of("castSpell").len(), 1);
    }
    let times = |id: &str| engine.opened.borrow().iter().filter(|o| *o == id).count();
    assert_eq!((times("b"), times("a")), (2, 5));
    // another question is another position
    assert!(!asks().open("b".into(), Some(&x(3))));
    assert_eq!(times("b"), 3);
}

/// Many lines begin with the same spell, which the Engine refuses (it knows a rule the net does not): it is asked for it once, not
/// once a line.
#[test]
fn a_move_refused_is_asked_once_whatever_the_lines_that_begin_with_it() {
    let first = Engine::new(vec![]).shows.borrow().clone();
    let deck = [creature("Bear", "2"), creature("Ox", "3"), mountain()];
    let hand = vec![
        card("b", creature("Bear", "2"), "p1"),
        card("x", creature("Ox", "3"), "p1"),
    ];
    let mut mine = lands(6);
    mine.extend((0..3).map(|i| card(&format!("m{i}"), creature("Bear", "2"), "p1")));
    let engine = Engine::new(vec![]);
    let decision = Decision::new(
        "priority:2:0:0".into(),
        "p1".into(),
        first,
        position("precombatMain", 20, hand, mine, vec![], &[]),
        Some(Rc::new(Refuses(engine.clone()))),
    );
    let answer = agent(&deck, Rc::default()).make_decision(&decision);
    assert_eq!(answer.get("actionId").py_str(), "pass");
    let opened = engine.opened.borrow();
    println!("BENCH openings: {} asked, {opened:?}", opened.len());
    assert!(!opened.is_empty());
    for id in opened.iter() {
        // (as it is, and with what is stated of it)
        assert!(
            opened.iter().filter(|o| *o == id).count() <= 2,
            "{opened:?}"
        );
    }
}

fn lands(n: usize) -> Vec<Ir> {
    (0..n)
        .map(|i| card(&format!("l{i}"), mountain(), "p1"))
        .collect()
}

#[test]
fn what_is_answered_is_offered_when_it_is() {
    // the Bear is the only card it may pay for: the others are looked at after it
    let dear = |name: &str| creature(name, "9").with("manaCost", "{8}{R}");
    let deck = [
        creature("Bear", "2"),
        dear("Wurm"),
        dear("Whale"),
        dear("Giant"),
        mountain(),
    ];
    let hand = vec![
        card("b", creature("Bear", "2"), "p1"),
        card("w1", dear("Wurm"), "p1"),
        card("w2", dear("Whale"), "p1"),
        card("w3", dear("Giant"), "p1"),
    ];
    for _ in 0..5 {
        let engine = Engine::new(vec![("b", vec![cast("b", "Bear")])]);
        let agent = agent(&deck, Rc::default());
        let decision = engine.asks(position(
            "precombatMain",
            20,
            hand.clone(),
            lands(2),
            vec![],
            &[],
        ));
        let answer = agent.make_decision(&decision);
        let opened = engine.opened.borrow().clone();
        assert!(engine.takes(&answer), "{answer:?} after {opened:?}");
        assert_eq!(answer.get("actionId").py_str(), "cast:hand:b:0:0:0");
        assert!(
            opened.iter().any(|id| id.starts_with('w')) && opened.last().is_some_and(|i| i == "b"),
            "{opened:?}"
        );
        assert_eq!(counted(&agent, "offer.gone"), 0);
    }
}

#[test]
fn before_the_main_phase_its_plays_wait() {
    let bauble = || {
        ir!({"id": "Trinket", "name": "Trinket", "typeLine": "Artifact Creature — Test", "manaCost": "{0}",
             "power": "2", "toughness": "2", "rules": none()})
    };
    let deck = [bauble(), creature("Bear", "2"), mountain()];
    for step in ["upkeep", "draw", "combatDamage", "endCombat"] {
        let engine = Engine::new(vec![]);
        let agent = agent(&deck, Rc::default());
        let hand = vec![
            card("t", bauble(), "p1"),
            card("b", creature("Bear", "2"), "p1"),
        ];
        let answer =
            agent.make_decision(&engine.asks(position(step, 20, hand, lands(3), vec![], &[])));
        assert_eq!(answer.get("actionId").py_str(), "pass", "{step}");
    }
}

#[test]
fn a_card_that_may_be_suspended_is_weighed_whole() {
    let rule = ir!({"kind": "keywordAbility", "source": ir!({"kind": "self"}),
        "ability": ir!({"kind": "suspend", "timeCounters": 4_i64, "cost": ir!({"kind": "payMana", "manaCost": "{R}"})})});
    let late = || {
        ir!({"id": "Late", "name": "Late", "typeLine": "Sorcery", "manaCost": "", "colors": Ir::list(["R"]),
             "rules": Ir::list([rule.clone(), ir!({"kind": "spellAbility", "source": ir!({"kind": "self"}),
                "effects": Ir::list([ir!({"kind": "drawCards", "count": ir!({"kind": "integer", "value": 3_i64}),
                    "player": ir!({"kind": "controllerOf", "object": ir!({"kind": "self"})})})])})])})
    };
    let deck = [late(), creature("Bear", "2"), mountain()];
    let suspend = ir!({"id": "suspend:t", "kind": "activateAbility", "label": "Suspend Late", "cardInstanceId": "t"});
    for lands_ in [1, 2, 3] {
        for step in ["precombatMain", "postcombatMain"] {
            let engine = Engine::new(vec![
                ("t", vec![suspend.clone()]),
                ("b", vec![cast("b", "Bear")]),
            ]);
            let agent = agent(&deck, Rc::default());
            let hand = vec![
                card("t", late(), "p1"),
                card("b", creature("Bear", "2"), "p1"),
            ];
            let mine = lands(lands_);
            let answer =
                agent.make_decision(&engine.asks(position(step, 20, hand, mine, vec![], &[])));
            assert!(engine.takes(&answer));
            let errors: Vec<Sym> = agent.value_errors.borrow().clone();
            assert!(errors.is_empty(), "{lands_} lands, {step}: {errors:?}");
        }
    }
}

/// "X charge counters. Whenever a player casts a spell with mana value equal to them, counter that spell."
#[test]
fn a_number_that_would_be_countered_is_left_out_of_the_choice() {
    let chalice = || ir!({"id": "Chalice", "name": "Chalice", "typeLine": "Artifact", "manaCost": "{X}{X}", "rules": Ir::list([ir!({"event": ir!({"kind": "wouldEnterBattlefield", "object": ir!({"kind": "self"})}), "kind": "replacementEffect", "replacement": Ir::list([ir!({"count": ir!({"decisionId": "xValue", "kind": "decisionResult"}), "counter": "charge", "kind": "putEnteringCounters"})]), "source": ir!({"kind": "self"})}), ir!({"effects": Ir::list([ir!({"kind": "counterSpell", "spell": ir!({"kind": "triggeringStackObject"})})]), "event": ir!({"anyPlayer": true, "kind": "spellCast", "where": ir!({"kind": "compare", "left": ir!({"kind": "manaValueOf", "object": ir!({"kind": "candidate"})}), "operator": "==", "right": ir!({"counter": "charge", "kind": "countCounters", "object": ir!({"kind": "self"})})})}), "kind": "triggeredAbility", "source": ir!({"kind": "self"})})])});
    let deck = [chalice(), creature("Bear", "2"), mountain()];
    for (n, owner) in [(0_i64, "p1"), (0, "p2"), (2, "p2"), (4, "p1")] {
        let engine = Engine::new(vec![("b", vec![cast("b", "Bear")])]);
        let agent = agent(&deck, Rc::default());
        let hand = vec![
            card("x", chalice(), "p1"),
            card("b", creature("Bear", "2"), "p1"),
        ];
        let there = card("y", chalice(), owner).with("counters", ir!({"charge": n}));
        let (mut mine, mut theirs) = (lands(8), vec![]);
        if owner == "p1" {
            mine.push(there);
        } else {
            theirs.push(there);
        }
        agent.make_decision(&engine.asks(position("precombatMain", 20, hand, mine, theirs, &[])));
        let errors: Vec<Sym> = agent.value_errors.borrow().clone();
        assert!(errors.is_empty(), "{n} on {owner}'s: {errors:?}");
    }
}
