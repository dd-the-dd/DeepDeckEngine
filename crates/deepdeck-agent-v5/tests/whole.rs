//! A decision is read on a net that lacks nothing of its position, and an attack is made of what the Engine offers.

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::agent::whole::{lacking, unread};
use deepdeck_agent_v5::outside::Options;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Map, Sym, ir};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub fn none() -> Ir {
    Ir::list(Vec::<Ir>::new())
}

pub fn creature(name: &str, size: &str) -> Ir {
    ir!({"id": name, "name": name, "typeLine": "Creature — Test", "manaCost": "{1}{R}", "power": size, "toughness": size,
         "colors": Ir::list(["R"]), "rules": none()})
}
pub fn mountain() -> Ir {
    ir!({"id": "Mountain", "name": "Mountain", "typeLine": "Basic Land — Mountain", "manaCost": "", "rules": none()})
}

pub fn card(id: &str, definition: Ir, owner: &str) -> Ir {
    ir!({"instanceId": id, "owner": owner, "controller": owner, "tapped": false, "definition": definition})
}

pub fn position(
    step: &str,
    life: i64,
    hand: Vec<Ir>,
    mine: Vec<Ir>,
    theirs: Vec<Ir>,
    attacking: &[&str],
) -> Ir {
    let seat = |id: &str, life: i64, hand: Vec<Ir>, there: Vec<Ir>| {
        ir!({"id": id, "life": life, "handCount": hand.len(), "hand": Ir::list(hand), "libraryCount": 40_i64, "battlefield": Ir::list(there),
             "graveyard": none(), "exile": none(), "manaPool": Ir::empty(), "landPlaysRemaining": 1_i64})
    };
    let attackers = attacking
        .iter()
        .map(|id| ir!({"attackerId": *id}))
        .collect::<Vec<Ir>>();
    ir!({"turnNumber": 5_i64, "activePlayer": 0_i64, "step": step, "stack": none(),
         "combat": ir!({"attackers": Ir::list(attackers), "blockers": none()}),
         "players": Ir::list(vec![seat("p1", 20, hand, mine), seat("p2", life, vec![], theirs)])})
}

pub fn asked(kind: &str, options: Vec<Ir>, observation: Ir) -> Decision {
    let raw = ir!({"id": "d", "kind": kind, "playerId": "p1", "options": Ir::list(options)});
    Decision::new("d".into(), "p1".into(), raw, observation, None)
}

fn attack(id: &str, name: &str) -> Ir {
    ir!({"id": format!("attack:{id}"), "kind": "declareAttacker", "label": format!("Attack with {name}"), "cardInstanceId": id,
         "attackerId": id, "targets": ir!({"defender": ir!({"player": ir!({"playerId": "p2"})})})})
}
fn finish() -> Ir {
    ir!({"id": "finish", "kind": "finishAttackers", "label": "Finish declaring attackers"})
}
pub fn offer(kind: &str, id: &str) -> Ir {
    ir!({"id": format!("{kind}:{id}"), "kind": kind, "label": "a move", "cardInstanceId": id})
}

/// Playbook v2 decides no priority, no attack and no block.
struct Quiet;

impl Table for Quiet {
    fn fallback(&self, decision: &Decision) -> Ir {
        panic!("Playbook v2 was asked: {}", decision.kind())
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, _: &Ir) -> Ir {
        panic!("nothing is to be proposed")
    }
}

/// Every net is made when it is asked, but for those of whole decks while `slow`, and none at all while `late`.
#[derive(Default)]
pub struct AtOnce {
    done: RefCell<Vec<Made>>,
    slow: Cell<bool>,
    late: Cell<bool>,
}

impl Ahead for AtOnce {
    fn now(&self) -> f64 {
        0.0
    }
    fn ask(&self, want: Want, _: bool) {
        if self.late.get() || self.slow.get() && !want.near {
            return;
        }
        let net = want.make(&Breath::default());
        self.done.borrow_mut().push(Made {
            key: want.key,
            net,
            ms: 1.0,
            near: want.near,
        });
    }
    fn wait(&self, key: Sym, _: f64) -> bool {
        self.done.borrow().iter().any(|made| made.key == key)
    }
    fn finished(&self) -> Vec<Made> {
        self.done.take()
    }
    fn busy(&self, _: Sym, _: bool) -> bool {
        false
    }
    fn remaining(&self, _: Sym) -> f64 {
        0.0
    }
    fn spent(&self, _: Sym) -> f64 {
        0.0
    }
    fn hold(&self, _: bool) {}
    fn forget(&self) {
        self.done.borrow_mut().clear();
    }
    fn make_now(&self, want: &Want, _: Option<f64>) -> Result<Brought, Sym> {
        if self.late.get() {
            return Err("no time is left".into());
        }
        want.make(&Breath::default())
    }
    fn rules(&self, _: Sym, _: bool) -> Option<Vec<Ir>> {
        None
    }
}

pub fn agent(deck: &[Ir], ahead: Rc<AtOnce>) -> TreeAgent {
    let work = Counted {
        readings: 200,
        turns: 40,
        all_in: 4,
        positions: 20,
        hands: 6,
    };
    let agent = TreeAgent::new(
        Rc::new(Quiet),
        ahead,
        &Options::default(),
        10.0,
        "known".into(),
        TURNS,
        Some(work),
    );
    agent.face(&Map::default(), vec![], false);
    let deck: Vec<Ir> = deck
        .iter()
        .map(|c| c.with("quantity", 4_i64).with("section", "main"))
        .collect();
    agent.use_deck(&deck);
    agent
}

pub fn chosen(agent: &TreeAgent, decision: &Decision) -> String {
    agent.make_decision(decision).get("actionId").py_str()
}

pub fn counted(agent: &TreeAgent, what: &str) -> i64 {
    agent
        .value_counters
        .borrow()
        .get(&Sym::new(what))
        .copied()
        .unwrap_or(0)
}

/// What the last decision was told with.
fn told(agent: &TreeAgent, key: &str) -> Vec<String> {
    let record = agent.decision_record().expect("it was weighed");
    record.get(key).items().iter().map(Ir::py_str).collect()
}

#[test]
fn a_net_lacks_what_it_was_not_made_with() {
    let net = build_petri_net(
        &[creature("Bear", "2"), mountain()],
        &[creature("Wurm", "5")],
        false,
        0,
        None,
        &Breath::default(),
    );
    let at = |hand: Vec<Ir>, mine: Vec<Ir>, theirs: Vec<Ir>, options: Vec<Ir>| {
        asked(
            "priority",
            options,
            position("precombatMain", 20, hand, mine, theirs, &[]),
        )
    };
    let names = |found: deepdeck_net::Set<Sym>| {
        found
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<String>>()
    };
    let (bear, wurm, ogre) = (
        || creature("Bear", "2"),
        || creature("Wurm", "5"),
        || creature("Ogre", "3"),
    );
    let whole = at(
        vec![card("h1", bear(), "p1")],
        vec![card("l1", mountain(), "p1")],
        vec![card("w1", wurm(), "p2")],
        vec![
            offer("castSpell", "h1"),
            offer("activateAbility", "l1").with("decisions", ir!({"manaAbility": true})),
        ],
    );
    assert!(lacking(&net, &whole).is_empty() && unread(&net, &whole).is_empty());
    let hand = at(vec![card("h1", ogre(), "p1")], vec![], vec![], vec![]);
    assert_eq!(names(lacking(&net, &hand)), ["Ogre"]);
    let played = at(vec![], vec![card("o1", ogre(), "p1")], vec![], vec![]);
    assert_eq!(names(lacking(&net, &played)), ["Ogre"]);
    // (a card counts on its owner's side)
    let other = at(vec![], vec![], vec![card("b1", bear(), "p2")], vec![]);
    assert_eq!(names(lacking(&net, &other)), ["Bear"]);
    // a move the net has none for: its card is there
    let move_ = at(
        vec![card("h1", bear(), "p1")],
        vec![],
        vec![],
        vec![offer("activateAbility", "h1")],
    );
    assert!(lacking(&net, &move_).is_empty());
    assert_eq!(names(unread(&net, &move_)), ["activate:Bear"]);
}

#[test]
fn an_older_net_that_lacks_a_card_in_play_is_not_read() {
    let ahead = Rc::new(AtOnce::default());
    let agent = agent(&[creature("Bear", "2"), mountain()], ahead.clone());
    let at = |theirs: Vec<Ir>| {
        let mine = vec![card("b1", creature("Bear", "2"), "p1")];
        asked(
            "attackers",
            vec![attack("b1", "Bear"), finish()],
            position("declareAttackers", 2, vec![], mine, theirs, &[]),
        )
    };
    assert_eq!(chosen(&agent, &at(vec![])), "attack:b1");
    assert!(told(&agent, "net").is_empty() && told(&agent, "lacks").is_empty());
    // the net of the new position is not made in time, and the last one knows no Wurm: the cards at hand are read
    ahead.slow.set(true);
    let next = at(vec![card("w1", creature("Wurm", "5"), "p2")]);
    *agent.planner.combat.borrow_mut() = None; // (another combat)
    assert_eq!(chosen(&agent, &next), "finish");
    assert_eq!(told(&agent, "net"), ["atHand"]);
    assert!(told(&agent, "lacks").is_empty());
    assert_eq!(counted(&agent, "reads.atHand"), 1);
}

#[test]
fn the_attack_is_made_of_what_the_engine_offers() {
    let deck = [creature("Bear", "2"), creature("Ogre", "3"), mountain()];
    let mine = || {
        vec![
            card("b1", creature("Bear", "2"), "p1"),
            card("o1", creature("Ogre", "3"), "p1"),
        ]
    };
    let at = |options: Vec<Ir>, attacking: &[&str]| {
        asked(
            "attackers",
            options,
            position("declareAttackers", 2, vec![], mine(), vec![], attacking),
        )
    };
    // no attack for the Ogre: the Bear wins alone
    let one = agent(&deck, Rc::default());
    assert_eq!(
        chosen(&one, &at(vec![attack("b1", "Bear"), finish()], &[])),
        "attack:b1"
    );
    assert_eq!(chosen(&one, &at(vec![finish()], &["b1"])), "finish");
    assert_eq!(
        counted(&one, "fallback.noNet") + counted(&one, "fallback.noLine"),
        0
    );

    // the Engine does not take the attacker chosen first: the other one attacks, and it is not asked again
    let two = agent(&deck, Rc::default());
    let both = || vec![attack("b1", "Bear"), attack("o1", "Ogre"), finish()];
    let first = chosen(&two, &at(both(), &[]));
    let (refused, other) = if first == "attack:b1" {
        ("b1", "o1")
    } else {
        ("o1", "b1")
    };
    assert_eq!(first, format!("attack:{refused}"));
    assert_eq!(chosen(&two, &at(both(), &[])), format!("attack:{other}"));
    let left = vec![attack(refused, "the one refused"), finish()];
    assert_eq!(chosen(&two, &at(left, &[other])), "finish");
    assert_eq!(counted(&two, "combat.ignored"), 1);
}

/// What a decision that was not weighed says of it: why, and how it was made.
fn without(agent: &TreeAgent) -> Vec<String> {
    told(agent, "without")
}

#[test]
fn with_no_whole_net_what_commits_the_least_is_answered() {
    let ahead = Rc::new(AtOnce::default());
    ahead.late.set(true);
    let agent = agent(&[creature("Bear", "2"), mountain()], ahead.clone());
    let mine = || vec![card("b1", creature("Bear", "2"), "p1")];
    let at = |kind: &str, options: Vec<Ir>, step: &str| {
        asked(
            kind,
            options,
            position(step, 2, vec![], mine(), vec![], &[]),
        )
    };
    let pass = || ir!({"id": "pass", "kind": "passPriority", "label": "Pass priority"});
    let main = at(
        "priority",
        vec![offer("activateAbility", "b1"), pass()],
        "precombatMain",
    );
    assert_eq!(chosen(&agent, &main), "pass");
    assert_eq!(without(&agent), ["noNet", "least"]);
    let attackers = at(
        "attackers",
        vec![attack("b1", "Bear"), finish()],
        "declareAttackers",
    );
    assert_eq!(chosen(&agent, &attackers), "finish");
    // (an attack the Engine requires is made)
    let required = at("attackers", vec![attack("b1", "Bear")], "declareAttackers");
    assert_eq!(chosen(&agent, &required), "attack:b1");
    assert_eq!(counted(&agent, "without.least"), 3);
    assert_eq!(counted(&agent, "without.why.noNet"), 3);
    // once the nets are there, it is weighed
    ahead.late.set(false);
    assert_eq!(chosen(&agent, &attackers), "attack:b1");
    assert!(without(&agent).is_empty());
}

#[test]
fn with_no_whole_net_the_plan_goes_on() {
    let ahead = Rc::new(AtOnce::default());
    let agent = agent(&[creature("Bear", "2"), mountain()], ahead.clone());
    let pass = || ir!({"id": "pass", "kind": "passPriority", "label": "Pass priority"});
    let land = |id: &str| card(id, mountain(), "p1");
    // one land in play, one in hand: the land, then the Bear it pays for
    let before = position(
        "precombatMain",
        20,
        vec![card("h1", creature("Bear", "2"), "p1"), land("l2")],
        vec![land("l1")],
        vec![],
        &[],
    );
    let first = asked("priority", vec![offer("playLand", "l2"), pass()], before);
    assert_eq!(chosen(&agent, &first), "playLand:l2");
    assert!(without(&agent).is_empty());
    ahead.late.set(true);
    agent.planner.nets.borrow_mut().clear();
    let after = position(
        "precombatMain",
        20,
        vec![card("h1", creature("Bear", "2"), "p1")],
        vec![land("l1"), land("l2")],
        vec![],
        &[],
    );
    let played = |player: &Ir| player.with("landPlaysRemaining", 0_i64);
    let players = after
        .get("players")
        .items()
        .iter()
        .map(played)
        .collect::<Vec<Ir>>();
    let after = after.with("players", Ir::list(players));
    let next = asked("priority", vec![offer("castSpell", "h1"), pass()], after);
    assert_eq!(chosen(&agent, &next), "castSpell:h1");
    assert_eq!(without(&agent), ["noNet", "plan"]);
}

#[test]
fn a_second_combat_of_the_turn_is_planned_too() {
    let deck = [creature("Bear", "2"), mountain()];
    let at = |options: Vec<Ir>, life: i64, attacking: &[&str]| {
        let mine = vec![card("b1", creature("Bear", "2"), "p1")];
        asked(
            "attackers",
            options,
            position("declareAttackers", life, vec![], mine, vec![], attacking),
        )
    };
    let agent = agent(&deck, Rc::default());
    assert_eq!(
        chosen(&agent, &at(vec![attack("b1", "Bear"), finish()], 4, &[])),
        "attack:b1"
    );
    assert_eq!(chosen(&agent, &at(vec![finish()], 4, &["b1"])), "finish");
    assert_eq!(
        chosen(&agent, &at(vec![attack("b1", "Bear"), finish()], 2, &[])),
        "attack:b1"
    );
    assert_eq!(chosen(&agent, &at(vec![finish()], 2, &["b1"])), "finish");
    assert_eq!(counted(&agent, "combat"), 2);
    assert_eq!(counted(&agent, "combat.ignored"), 0);
}
