//! "You may pay ... When you do, ... target ...": each end the Engine allows is one the net does, and the other way round.

use super::tolls::{left, net_left};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::sym;

const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const OX: Printed = ("Ox", "Creature — Ox", "{3}", "5/5", "");
const CAT: Printed = ("Cat", "Creature — Cat", "{1}", "3/3", "");
const RAT: Printed = ("Rat", "Creature — Rat", "{1}", "1/1", "");
const OWL: Printed = ("Owl", "Creature — Bird", "{1}", "1/1", "");
const BOLT: Printed = (
    "Bolt",
    "Instant",
    "{R}",
    "",
    "Bolt deals 3 damage to any target.",
);
const MINE: [Printed; 4] = [MOUNTAIN, CAT, BOLT, RAT];
const THEIRS: [Printed; 3] = [MOUNTAIN, OX, OWL];

/// A creature that does this as it enters or attacks.
fn asking(name: &'static str, text: &str) -> Printed {
    let text = Box::leak(text.to_owned().into_boxed_str());
    (name, "Creature — Beast", "{1}", "4/4", text)
}

fn cards(names: &[&str]) -> Vec<Value> {
    names
        .iter()
        .map(|name| json!({"definitionId": name}))
        .collect()
}

/// Permanents, each told apart from the others of its name.
fn row(cards: &[&str]) -> Vec<Value> {
    let placed = cards.iter().enumerate().map(|(n, name)| {
        let mut card = at(name, json!({}));
        card["localId"] = json!(format!("{name} {n}"));
        card
    });
    placed.collect()
}

/// What each player has at the end, my energy and the counters on my creatures beside.
fn shown(both: [String; 2], energy: f64, counters: BTreeSet<String>) -> String {
    format!("{} | energy {energy} {counters:?} / {}", both[0], both[1])
}

/// Every way the Engine goes on from `position` once `begun` has taken the first steps: what `begun` does not answer is asked
/// in each way, until nothing waits.
fn engine_ends(
    table: &Table,
    position: &Value,
    begun: impl Fn(&GameState, &EngineDecisionRequest) -> Option<usize>,
) -> BTreeSet<String> {
    let (mut ends, mut scripts) = (BTreeSet::new(), vec![Vec::<usize>::new()]);
    while let Some(script) = scripts.pop() {
        let (mut asked, mut started) = (0, false);
        let (state, _) = table.play(position, |state, request| {
            if let Some(first) = begun(state, request) {
                started = true;
                return Some(first);
            }
            // (no priority is asked of who can only pass: the next step may come first)
            let steps = [
                DecisionKind::Priority,
                DecisionKind::Attackers,
                DecisionKind::Blockers,
            ];
            if started && state.stack.is_empty() && steps.contains(&request.kind) {
                return None;
            }
            if request.kind == DecisionKind::Priority {
                let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
                return request.options.iter().position(pass);
            }
            let taken = script.get(asked).copied().unwrap_or_else(|| {
                let next = (1..request.options.len()).map(|n| {
                    let mut other = script.clone();
                    other.resize(asked, 0);
                    other.push(n);
                    other
                });
                scripts.extend(next);
                0
            });
            asked += 1;
            Some(taken)
        });
        let energy = state.players[0].counters.get("energy").copied();
        let energy = energy.map_or(0.0, |n| n as f64);
        let creatures = state.players[0].battlefield.iter();
        let counters = creatures.flat_map(|card| {
            let name = card.definition.name.clone();
            let counted = card.counters.iter().filter(|(_, n)| **n > 0);
            let counted = counted.map(|(counter, n)| format!("{name} {counter} {n}"));
            let rules = card.definition.rules.iter().map(|rule| json!(rule));
            let gained = rules.filter(|rule| !rule["temporaryUntilTurn"].is_null());
            let gained = gained.map(|rule| {
                let keyword = rule["ability"]["kind"].as_str().unwrap_or("?").to_owned();
                format!("{name} gains {keyword}")
            });
            counted.chain(gained).collect::<Vec<_>>()
        });
        let both = [left(&state, 0), left(&state, 1)];
        ends.insert(shown(both, energy, counters.collect()));
    }
    ends
}

/// Every end of the net's from there: each way to resolve what waits.
fn net_ends(net: &Live, from: Marking, mine: &[Printed]) -> BTreeSet<String> {
    let (mut open, mut ends) = (vec![net.settle(&from)], BTreeSet::new());
    while let Some(m) = open.pop() {
        let waits = m
            .iter()
            .any(|(p, n)| n > 0.0 && (p.starts_with("trig:") || p.starts_with("toll:")));
        if !waits {
            let both = [("me", mine), ("opponent", &THEIRS[..])];
            let both = both.map(|(side, cards)| net_left(net, &m, cards, side));
            let counted = m.iter().filter(|(_, n)| *n > 0.0);
            let counters = counted.filter_map(|(p, n)| {
                let own = p.strip_prefix("ctr:me:").map(|name| (name, "+1/+1"));
                let (name, counter) =
                    own.or_else(|| p.strip_prefix("pctr:me:")?.rsplit_once(':'))?;
                let name = name.split('+').next()?;
                Some(format!("{name} {counter} {n}"))
            });
            // (a creature that gained keywords is in a kind of its own, named by them)
            let placed = m.iter().filter(|(p, n)| *n > 0.0 && p.contains('+'));
            let gained = placed.flat_map(|(p, _)| {
                let there = ["bf", "tapped", "new", "atk"]
                    .iter()
                    .find_map(|zone| p.strip_prefix(&format!("{zone}:me:")));
                let mut words = there.unwrap_or_default().split('+');
                let name = words.next().unwrap_or_default().to_owned();
                words
                    .map(|keyword| format!("{name} gains {keyword}"))
                    .collect::<Vec<_>>()
            });
            let told = counters.chain(gained).collect();
            ends.insert(shown(both, m.at(sym!("counters:me")), told));
            continue;
        }
        let next: Vec<_> = net
            .enabled_transitions(&m)
            .into_iter()
            .filter(|t| t.is("trigger") || t.told("owes").truthy())
            .collect();
        assert!(
            !next.is_empty(),
            "the trigger is stuck: {:?}",
            m.iter().collect::<Vec<_>>()
        );
        open.extend(next.iter().map(|t| net.settle(&net.fire(&m, t))));
    }
    ends
}

/// `subject` is cast with two mana more than it costs; I have three energy.
#[track_caller]
fn same(subject: Printed, theirs: &[&str], ways: usize) {
    let mine: Vec<Printed> = [subject].into_iter().chain(MINE).collect();
    let table = Table::new(&mine.repeat(3), &THEIRS.repeat(3));
    // (tapped: only the pool pays)
    let mut there = row(&["Cat", "Mountain"]);
    there[1]["tapped"] = json!(true);
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": cards(&[subject.0, "Bolt", "Rat"]), "counters": {"energy": 3},
         "battlefield": there, "graveyard": cards(&["Rat"]), "manaPool": ["C", "C", "C"]},
        {"playerId": "opponent", "life": 20, "battlefield": row(theirs)}]});
    let engine = engine_ends(&table, &position, |state, request| {
        let casts = |o: &LegalAction| {
            let card = o.card_instance_id.as_ref();
            o.kind == ActionKind::CastSpell
                && card.is_some_and(|id| name_of(state, id) == subject.0)
        };
        request.options.iter().position(casts)
    });
    let (state, _) = table.play(&position, |_, _| None);
    let start = table.marking(&state, "me");
    let cast = table
        .net
        .enabled_transitions(&start)
        .into_iter()
        .find(|t| t.is("cast") && t.of("me") && t.card.is_some_and(|c| c == *subject.0))
        .expect("the net can cast it");
    let net = net_ends(table.net, table.net.fire(&start, &cast), &mine);
    assert_eq!(net, engine, "{}", subject.4);
    assert_eq!(engine.len(), ways, "{}: {engine:#?}", subject.4);
}

fn entering(cost: &str, then: &str) -> Printed {
    let text = format!("When this creature enters, you may {cost}. When you do, {then}");
    asking("Asker", &text)
}
const DESTROY: &str = "destroy target creature an opponent controls.";

#[test]
fn a_target_is_chosen_once_mana_life_or_energy_is_paid() {
    for cost in ["pay {2}", "pay 2 life", "pay {E}{E}"] {
        // no, or yes and each of the two
        same(entering(cost, DESTROY), &["Ox", "Owl"], 3);
        // paid for nothing: the trigger has no target (the mana left is not told)
        let ways = if cost == "pay {2}" { 1 } else { 2 };
        same(entering(cost, DESTROY), &[], ways);
    }
    for dear in ["pay {3}", "pay {E}{E}{E}{E}"] {
        same(entering(dear, DESTROY), &["Ox"], 1);
    }
}

#[test]
fn a_target_is_chosen_once_a_card_or_a_permanent_is_given_up() {
    // the Cat or the creature itself, then the Ox or the Owl
    same(entering("sacrifice a creature", DESTROY), &["Ox", "Owl"], 5);
    same(
        entering("sacrifice another creature", DESTROY),
        &["Ox", "Owl"],
        3,
    );
    same(
        entering("sacrifice this creature", DESTROY),
        &["Ox", "Owl"],
        3,
    );
    same(entering("discard a card", DESTROY), &["Ox"], 3);
    same(
        entering("return a land you control to its owner's hand", DESTROY),
        &["Ox"],
        2,
    );
    // what is given up is gone before the target is chosen
    let any = "destroy target creature.";
    same(entering("sacrifice another creature", any), &["Ox"], 3);
}

#[test]
fn an_attack_makes_it_trigger_once() {
    // no, or yes and each of the two
    attacks("tap target creature an opponent controls.", 3);
    // no, or yes and each of my three attackers
    let counters = "put two +1/+1 counters and a flying counter on target attacking creature.";
    attacks(counters, 4);
    attacks("put a flying counter on target attacking creature.", 4);
}

#[test]
fn a_counter_and_keywords_go_to_the_same_target() {
    // no, or yes and each of my three attackers
    let one =
        "put a +1/+1 counter on target attacking creature. It gains trample until end of turn.";
    attacks(one, 4);
    let two = "put a +1/+1 counter on target attacking creature. It gains trample and lifelink until end of turn.";
    attacks(two, 4);
    // the one that has the keyword already gets the counter
    let flying =
        "put a +1/+1 counter on target attacking creature. It gains flying until end of turn.";
    attacks(flying, 4);
}

#[track_caller]
fn attacks(then: &str, ways: usize) {
    let text = format!("Whenever you attack, you may pay {{E}}{{E}}. When you do, {then}");
    let text = &*Box::leak(text.into_boxed_str());
    let guide = asking("Guide", text);
    let mine: Vec<Printed> = [guide].into_iter().chain(MINE).collect();
    let table = Table::new(&mine.repeat(3), &THEIRS.repeat(3));
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": row(&["Guide", "Cat", "Rat"]), "counters": {"energy": 5}},
        {"playerId": "opponent", "life": 20, "battlefield": row(&["Ox", "Owl"])}]});
    let attacks = |request: &EngineDecisionRequest| {
        let one = |o: &LegalAction| o.attacker_id.is_some();
        request.options.iter().position(one)
    };
    let engine = engine_ends(&table, &position, |_, request| {
        (request.kind == DecisionKind::Attackers)
            .then(|| attacks(request).unwrap_or_else(|| request.options.len() - 1))
    });
    let (state, _) = table.play(&position, |_, request| {
        (request.kind != DecisionKind::Attackers).then(|| {
            let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
            request.options.iter().position(pass).expect("a pass")
        })
    });
    let net = table.net;
    let mut m = table.marking(&state, "me");
    for name in ["Guide", "Cat", "Rat"] {
        let attack = net.transitions.need(sym!("attack:me:{name}"));
        assert!(net.enabled(&m, &attack), "{name} attacks");
        m = net.fire(&m, &attack);
        assert_eq!(
            m.at(sym!("trig:me:Guide:0")),
            1.0,
            "once, however many attack"
        );
    }
    // (the Engine taps an attacker, the net has it in its own place)
    let board = |ends: BTreeSet<String>| -> BTreeSet<String> {
        let opponent = |end: String| end.split("| energy").nth(1).map(str::to_owned);
        ends.into_iter().filter_map(opponent).collect()
    };
    let (engine, net) = (board(engine), board(net_ends(net, m, &mine)));
    assert_eq!(net, engine);
    assert_eq!(engine.len(), ways, "{engine:#?}");
}
