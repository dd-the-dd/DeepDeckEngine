//! A decision is read on a net that lacks nothing of its position, and an attack is made of what the Engine offers.

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_agent_v5::agent::planner::LARGE;
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::{TreeAgent, best_of};
use deepdeck_agent_v5::agent::whole::{lacking, unread};
use deepdeck_agent_v5::outside::Options;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Map, Sym, ir};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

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
fn offer(kind: &str, id: &str) -> Ir {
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

/// Every net is made when it is asked, but for those of whole decks while `slow`, those made beside the decisions while `alone`,
/// and none at all while `late`.
#[derive(Default)]
pub struct AtOnce {
    done: RefCell<Vec<Made>>,
    slow: Cell<bool>,
    late: Cell<bool>,
    alone: Cell<bool>,
    /// How many nets of the cards at hand were made.
    near: Cell<usize>,
}

impl Ahead for AtOnce {
    fn now(&self) -> f64 {
        0.0
    }
    fn ask(&self, want: Want, _: bool) {
        if self.late.get() || self.alone.get() || self.slow.get() && !want.near {
            return;
        }
        let net = want.make(&Breath::default());
        self.near.set(self.near.get() + usize::from(want.near));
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
        self.near.set(self.near.get() + 1);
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

/// My only attacker, a Bear, against a player at 2 life with these creatures.
fn bear_against(theirs: Vec<Ir>) -> Decision {
    let mine = vec![card("b1", creature("Bear", "2"), "p1")];
    asked(
        "attackers",
        vec![attack("b1", "Bear"), finish()],
        position("declareAttackers", 2, vec![], mine, theirs, &[]),
    )
}

/// Two lists whose whole net has more than `LARGE` transitions, a Bear in mine and a Wurm in theirs.
fn large_pair() -> (Vec<Ir>, Vec<Ir>) {
    let list = |first: Vec<Ir>, name: &str, n: usize| {
        let more = (0..n).map(|i| creature(&format!("{name} {i}"), "3"));
        first.into_iter().chain(more).collect::<Vec<Ir>>()
    };
    let mut n = 16;
    loop {
        let mine = list(vec![creature("Bear", "2"), mountain()], "Ogre", n);
        let theirs = list(vec![creature("Wurm", "5")], "Giant", n);
        let net = build_petri_net(&mine, &theirs, false, 0, None, &Breath::default());
        if net.transitions.len() > LARGE {
            return (mine, theirs);
        }
        n += 8;
    }
}

#[test]
fn a_listed_card_there_was_no_room_for_is_read_once_it_is_played() {
    let (mine, theirs) = large_pair();
    let ahead = Rc::new(AtOnce::default());
    let agent = agent(&mine, ahead.clone());
    let decks = [("p1", &mine), ("p2", &theirs)].map(|(p, list)| (Sym::new(p), list.clone()));
    agent.face(&decks.into_iter().collect(), vec![], false);
    // their list is known, and there is no room for it: the net has the cards seen, and there is no blocker
    assert_eq!(chosen(&agent, &bear_against(vec![])), "attack:b1");
    assert_eq!(told(&agent, "net"), ["fewerDecks"]);
    // the Wurm of that list is played: the next decision has it on its net
    let wurm = || vec![card("w1", creature("Wurm", "5"), "p2")];
    *agent.planner.combat.borrow_mut() = None; // (another combat)
    assert_eq!(chosen(&agent, &bear_against(wurm())), "finish");
    assert_eq!(told(&agent, "net"), ["fewerDecks"]);
    assert!(told(&agent, "lacks").is_empty() && told(&agent, "setAside").is_empty());
    // a Giant comes too, and its net is not made in time: the cards at hand are read, never the net without it
    ahead.slow.set(true);
    let both = [wurm(), vec![card("g1", creature("Giant 1", "3"), "p2")]].concat();
    *agent.planner.combat.borrow_mut() = None;
    assert_eq!(chosen(&agent, &bear_against(both)), "finish");
    assert_eq!(told(&agent, "net"), ["atHand"]);
    assert!(told(&agent, "lacks").is_empty());
    assert_eq!(counted(&agent, "reads.lacks"), 0);
}

#[test]
fn a_net_that_lacks_a_card_of_the_position_is_refused() {
    let ahead = Rc::new(AtOnce::default());
    ahead.slow.set(true);
    let deck = [creature("Bear", "2"), mountain()];
    let agent = agent(&deck, ahead.clone());
    let next = bear_against(vec![card("w1", creature("Wurm", "5"), "p2")]);
    // a net with no Wurm, kept as if it were the position's own
    let blind = || {
        let net = build_petri_net(&deck, &[], false, 0, None, &Breath::default());
        let key = agent.planner.listed(&next.game.raw, "p1".into()).key;
        let mut nets = agent.planner.nets.borrow_mut();
        nets.insert(key, Rc::new(Live::new(Arc::new(net))));
    };
    blind();
    assert_eq!(chosen(&agent, &next), "finish");
    assert_eq!(told(&agent, "net"), ["atHand"]);
    assert_eq!(told(&agent, "setAside"), ["Wurm"]);
    assert!(told(&agent, "lacks").is_empty());
    // no other net can be made: nothing is weighed
    ahead.late.set(true);
    agent.planner.nets.borrow_mut().clear();
    blind();
    *agent.planner.combat.borrow_mut() = None;
    assert_eq!(chosen(&agent, &next), "finish");
    assert_eq!(without(&agent), ["noNet", "least"]);
    assert!(told(&agent, "lacks").is_empty());
}

#[test]
fn a_card_from_outside_my_deck_is_read_with_the_cards_at_hand() {
    let agent = agent(&[creature("Bear", "2"), mountain()], Rc::default());
    let pass = ir!({"id": "pass", "kind": "passPriority", "label": "Pass priority"});
    let ogre = card("o1", creature("Ogre", "3"), "p1");
    let lands = vec![card("l1", mountain(), "p1"), card("l2", mountain(), "p1")];
    let at = position("precombatMain", 20, vec![ogre], lands, vec![], &[]);
    chosen(
        &agent,
        &asked("priority", vec![offer("castSpell", "o1"), pass], at),
    );
    assert!(without(&agent).is_empty());
    assert_eq!(told(&agent, "net"), ["atHand"]);
    assert_eq!(told(&agent, "setAside"), ["Ogre"]);
    assert!(told(&agent, "lacks").is_empty() && told(&agent, "unread").is_empty());
}

/// The nets a deck's agent has for one position of the cards at hand: read once with what was made on the decision's time, then
/// again with the time to make the larger ones beside it. How many were made, and each one kept.
fn at_hand_twice(deck: &[Ir]) -> (usize, Vec<String>) {
    let ahead = Rc::new(AtOnce::default());
    ahead.slow.set(true);
    ahead.alone.set(true);
    let agent = agent(deck, ahead.clone());
    let at = position(
        "precombatMain",
        20,
        vec![card("b1", creature("Bear", "2"), "p1")],
        vec![card("l1", mountain(), "p1"), card("l2", mountain(), "p1")],
        vec![card("w1", creature("Wurm", "5"), "p2")],
        &[],
    );
    let pass = ir!({"id": "pass", "kind": "passPriority", "label": "Pass priority"});
    let decision = asked("priority", vec![offer("castSpell", "b1"), pass], at);
    let first = agent.at_hand(&decision, true).expect("made here");
    assert_eq!(ahead.near.get(), 1);
    ahead.alone.set(false);
    let again = agent.at_hand(&decision, true).expect("made already");
    assert!(ahead.near.get() > 1 || Rc::ptr_eq(&first, &again));
    let nets = agent.planner.nets.borrow();
    let written = |net: &Rc<Live>| net.to_ir().json(false);
    (ahead.near.get(), nets.values().map(written).collect())
}

#[test]
fn the_same_cards_at_hand_make_one_net() {
    let bear = || creature("Bear", "2");
    let (made, nets) = at_hand_twice(&[bear(), mountain()]);
    assert_eq!((made, nets.len()), (1, 1));
    // a land a fetch land would find is not at hand yet: the larger net has it, and is another one
    let forest = ir!({"id": "Forest", "name": "Forest", "typeLine": "Basic Land — Forest", "manaCost": "", "rules": none()});
    let (made, nets) = at_hand_twice(&[bear(), mountain(), forest]);
    assert_eq!((made, nets.len()), (2, 2));
    assert_ne!(nets[0], nets[1]);
}

/// Several nets may stand in for one that is not made: the choice does not hang on which is stored first.
#[test]
fn of_the_nets_that_fit_the_most_complete_then_the_last_made_is_read() {
    // (its name, how well it fits, its moves), in the order they were made
    let read = |nets: &[(&'static str, i64, usize)]| {
        best_of(nets.iter().copied(), |net| net.1, |net| net.2).map(|net| net.0)
    };
    assert_eq!(read(&[("a", 1, 900), ("b", 2, 700)]), Some("b"));
    assert_eq!(read(&[("a", 2, 709), ("b", 2, 714)]), Some("b"));
    assert_eq!(read(&[("a", 2, 714), ("b", 2, 709)]), Some("a"));
    assert_eq!(read(&[("a", 2, 709), ("b", 2, 709)]), Some("b"));
    assert_eq!(read(&[]), None);
}

/// The Engine asks how many more times a move just chosen again may be made; 0 would make it a pass.
#[test]
fn a_move_made_again_may_be_made_as_often_as_the_engine_allows() {
    let seen = position(
        "precombatMain",
        20,
        vec![],
        vec![card("l", mountain(), "p1")],
        vec![],
        &[],
    );
    let option = ir!({"id": "choose-number:loopIterations", "kind": "chooseResolution", "label": "Choose a number"});
    let raw = asked("resolutionChoice", vec![option], seen.clone())
        .raw()
        .with("choice", ir!({"kind": "numberSelection", "decisionId": "loopIterations", "minimum": 0_i64, "maximum": 100_i64}));
    let asks = Decision::new("loop-iterations:5:0:9".into(), "p1".into(), raw, seen, None);
    let agent = agent(&[creature("Bear", "2"), mountain()], Rc::default());
    let answer = agent.make_decision(&asks);
    assert_eq!(answer.get("numberValue").num(), Some(100.0));
    assert_eq!(
        answer.get("actionId").py_str(),
        "choose-number:loopIterations"
    );
}

/// The answer of one iteration is not kept for the next ones: each has its own position.
#[test]
fn the_answers_of_a_repeated_move_are_asked_for_each_time() {
    let lands = vec![card("l", mountain(), "p1")];
    let seen = position("precombatMain", 20, vec![], lands, vec![], &[]);
    let option = |id: &str, policy: &str| {
        ir!({"id": id, "kind": "chooseResolution", "label": policy, "targets": Ir::empty(),
             "decisions": ir!({"loopChoicePolicy": policy})})
    };
    let options = vec![
        option("repeat-loop-choice:0", "repeat"),
        option("step-loop-choice:0", "step"),
    ];
    let raw = asked("resolutionChoice", options, seen.clone())
        .raw()
        .clone();
    let id = "loop-choice-policy:p1:dungeonRoom:3:0";
    let asks = Decision::new(id.into(), "p1".into(), raw, seen, None);
    let agent = agent(&[creature("Bear", "2"), mountain()], Rc::default());
    assert_eq!(chosen(&agent, &asks), "step-loop-choice:0");
}
