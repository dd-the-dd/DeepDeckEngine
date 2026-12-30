//! Protections given until end of turn: one model kind in the net, the moves of a protected creature written on demand
//! (`deepdeck_net::shields`). The proof: the same moves as the net with a kind for each set of protections.

use super::same_moves::{RUN, compare, letters, say};
use super::{Cards, basic, creature, initial, with_mana};
use deepdeck_net::build::builder::{build_petri_net, build_short_net, build_written_net};
use deepdeck_net::prune::{closure, pruned, seeds};
use deepdeck_net::shields::{Memo, Models, State, written_for};
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Expr, Ir, Live, Marking, PetriNet, Sym, Transition, ir, sym};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const FIXTURE: &str = include_str!("../fixtures/protections_ir.json");

fn coloured(name: &str, cost: &str, color: &str, size: &str) -> Ir {
    creature(name, size)
        .with("manaCost", cost)
        .with("colors", vec![Ir::from(color)])
}

/// The net an agent reads has no part of the compact form: each protection is a kind, each sacrifice one move.
#[test]
fn the_net_an_agent_reads_is_written_out() {
    let cards = Cards::read(FIXTURE).with(coloured("Bear", "{G}", "G", "2"));
    let mine = cards.four(&["Giver of Runes", "Bear", "Plains"]);
    let theirs = cards.four(&["Minsc & Boo, Timeless Heroes", "Bear", "Taiga"]);
    let net = build_petri_net(&mine, &theirs, false, 0, None, &Breath::default());
    assert!(Models::new(&net).is_none(), "a model kind");
    assert!(net.states.is_none());
    let side = Sym::new("me");
    let kind = |k: &str| net.kinds.contains_key(&(side, Sym::new(k)));
    assert!(kind("Bear+protection:W"), "one protection");
    let two = |(q, k): &(Sym, Sym)| *q == side && letters(k) == 2;
    assert!(net.kinds.keys().any(two), "two protections");
    let owed = |p: &Sym| p.contains(":reflex:") || p.contains("owed:") && p.contains(":enters:");
    assert!(!net.places.keys().any(owed), "a trigger of its own move");
}

/// Red damage to each creature: it targets nothing.
fn storm() -> Ir {
    let each = ir!({"kind": "eachPermanent", "where": ir!({"kind": "cardTypeContains", "value": "Creature"})});
    let dealt = ir!({"kind": "dealDamage", "amount": ir!({"kind": "integer", "value": 2_i64}), "recipient": each,
        "source": ir!({"kind": "self"})});
    let rule =
        ir!({"kind": "spellAbility", "source": ir!({"kind": "self"}), "effects": vec![dealt]});
    ir!({"name": "Storm", "typeLine": "Sorcery", "manaCost": "{1}{R}", "colors": vec![Ir::from("R")], "rules": vec![rule]})
}

/// The storm does nothing to a creature protected from red, and marks its damage on the others.
#[test]
fn damage_to_each_creature_leaves_out_one_protected_from_its_colour() {
    let cards = Cards::read(FIXTURE).with(coloured("Bear", "{G}", "G", "2"));
    let mine = cards.four(&["Giver of Runes", "Bear", "Plains"]);
    let mut theirs = cards.four(&["Mountain"]);
    theirs.extend(vec![storm(); 4]);
    let short = Arc::new(build_short_net(
        &mine,
        &theirs,
        false,
        0,
        None,
        &Breath::default(),
    ));
    let models = Arc::new(Models::new(&short).expect("a protection is given"));
    let made = written_for(&short, &models, &models.every(1));
    let swept = |place: &str| {
        let place = Sym::new(place);
        made.transitions
            .values()
            .any(|t| t.outputs.iter().any(|(p, _)| *p == place))
    };
    assert!(swept("swept:me:Bear"), "a creature with no protection");
    assert!(swept("swept:me:Bear+protection:W"), "protected from white");
    assert!(!swept("swept:me:Bear+protection:R"), "protected from red");
}

#[test]
fn the_moves_of_a_protected_creature_are_those_of_the_whole_net() {
    let cards = Cards::read(FIXTURE)
        .with(basic("Swamp"))
        .with(coloured("Bear", "{G}", "G", "2"))
        .with(coloured("Ogre", "{R}", "R", "3"));
    let giver = cards.four(&["Giver of Runes", "Plains"]);
    let fights = cards.four(&["Ogre", "Mountain"]);
    let removal = cards.four(&[
        "Swords to Plowshares",
        "Thalia, Guardian of Thraben",
        "Plains",
    ]);
    let both = cards.four(&["Giver of Runes", "Bear", "Plains"]);
    let armed = cards.four(&["Giver of Runes", "Shadowspear", "Plains"]);
    let lands = cards.four(&["Eiganjo, Seat of the Empire", "Karakas", "Plains"]);
    let mut sweep = cards.four(&["Bear", "Mountain"]);
    sweep.extend(vec![storm(); 4]);
    let mut wrong = 0;
    // what looks at a protection: a colour that blocks or strikes, a spell, damage to each creature, lands
    wrong += compare("Giver against damage to each creature", &both, &sweep, 2);
    wrong += compare("Giver against lands that aim", &giver, &lands, 1);
    for most in [1, 2] {
        wrong += compare("Giver against an Ogre", &giver, &fights, most);
        wrong += compare("an Ogre against Giver", &fights, &giver, most);
    }
    wrong += compare("Giver with an equipment", &armed, &fights, 2);
    wrong += compare("Giver against removal", &giver, &removal, 1);
    wrong += compare("Giver on both sides", &both, &both, 1);
    assert_eq!(wrong, 0, "moves that differ");
}

#[test]
fn a_creature_protected_from_the_source_is_no_target_even_when_it_only_is_marked() {
    let cards = Cards::read(FIXTURE).with(coloured("Bear", "{G}", "G", "2"));
    let mine = cards.four(&["Minsc & Boo, Timeless Heroes", "Bear", "Taiga"]);
    let theirs = cards.four(&["Giver of Runes", "Plains"]);
    let net = build_written_net(&mine, &theirs, 1);
    let aimed = |letter: &str| {
        net.transitions
            .values()
            .filter(|t| {
                t.id.starts_with("trigger:me:Minsc & Boo, Timeless Heroes:2:then")
            })
            .filter(|t| *t.told("target").text() == format!("Giver of Runes+protection:{letter}"))
            .count()
    };
    assert_eq!((aimed("R"), aimed("G")), (0, 0), "protected from it");
    assert!(aimed("W") > 0 && aimed("U") > 0, "protected from others");
    assert!(
        net.transitions
            .values()
            .any(|t| t.id.contains(":marked") && *t.told("target") == *"Giver of Runes"),
        "marked when the damage does not kill it"
    );
}

#[test]
fn the_blockers_of_a_protected_attacker_are_read_whole() {
    use deepdeck_net::zones::pair_blockers;
    assert_eq!(pair_blockers("pair:me:Bear:opponent:Ogre"), "opponent:Ogre");
    assert_eq!(
        pair_blockers("pair:opponent:Bear+protection:R:me:Ogre+Ogre"),
        "me:Ogre+Ogre"
    );
    // in the whole net: a removal spell at a protected attacker blocked by one creature or another is two moves, each named by
    // its blocker, and the attacker leaves the pair it is in
    let cards = Cards::read(FIXTURE)
        .with(coloured("Bear", "{G}", "G", "2"))
        .with(coloured("Ogre", "{R}", "R", "3"));
    let mine = cards.four(&["Giver of Runes", "Bear"]);
    let theirs = cards.four(&["Swords to Plowshares", "Ogre", "Plains"]);
    let net = build_written_net(&mine, &theirs, 1);
    let pair = deepdeck_net::Sym::new("pair:me:Bear+protection:U:opponent:Ogre");
    let taken: Vec<&Arc<Transition>> = net
        .transitions
        .values()
        .filter(|t| t.card.is_some_and(|c| *c == *"Swords to Plowshares") && t.takes(pair))
        .collect();
    assert!(!taken.is_empty(), "no Swords at a blocked attacker");
    for t in taken {
        assert!(t.id.contains("opponent"), "{}", t.id);
        assert!(
            t.id.ends_with("@Ogre") && !t.id.contains("protection@"),
            "{}",
            t.id
        );
    }
}

// -- what the net of two decks holds

/// What follows the card's name in a creature's: how it was derived.
fn derivation(kind: &str) -> String {
    kind.find('+')
        .map_or("(printed)".into(), |at| kind[at..].to_owned())
}

fn table(net: &PetriNet) {
    let rows = |title: &str, held: BTreeMap<String, usize>| {
        let mut held: Vec<_> = held.into_iter().collect();
        held.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        say(&format!("  {title}: {} in all", held.len()));
        for (what, n) in held.iter().take(45) {
            say(&format!("    {n:>7}  {what}"));
        }
    };
    let mut sources: BTreeMap<String, usize> = BTreeMap::new();
    let mut targets: BTreeMap<String, usize> = BTreeMap::new();
    for t in net.transitions.values() {
        *sources
            .entry(format!(
                "{} {} {}",
                t.kind,
                t.side.map_or("", |s| s.as_str()),
                t.card.map_or("", |c| c.as_str())
            ))
            .or_default() += 1;
        let aimed = t.told("target");
        *targets
            .entry(if aimed.is_null() {
                format!("{}: no target", t.kind)
            } else {
                format!("{} at {}", t.kind, derivation(aimed.text()))
            })
            .or_default() += 1;
    }
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for (side, kind) in net.kinds.keys() {
        *kinds
            .entry(format!("{side} {}", derivation(kind)))
            .or_default() += 1;
    }
    // the choices of one move: what is aimed at (and where it is), what is sacrificed (and where)
    let mut sides: BTreeMap<String, [std::collections::BTreeSet<String>; 3]> = BTreeMap::new();
    let mut moves: BTreeMap<String, usize> = BTreeMap::new();
    for t in net.transitions.values() {
        let Some(card) = t.card.filter(|_| {
            matches!(t.kind.as_str(), "activate" | "trigger") && !t.told("target").is_null()
        }) else {
            continue;
        };
        let (aimed, paid) = t.id.split_once('~').unwrap_or((&t.id, ""));
        let what = format!("{} {} {card}", t.kind, t.side.map_or("", |s| s.as_str()));
        *moves.entry(what.clone()).or_default() += 1;
        let [targets, marked, paids] = sides.entry(what).or_default();
        let targets = if aimed.contains(":marked") {
            marked
        } else {
            targets
        };
        targets.insert(aimed.to_owned());
        paids.insert(paid.to_owned());
    }
    let mut sides: Vec<_> = sides.into_iter().collect();
    sides.sort_by_key(|(what, _)| std::cmp::Reverse(moves[what]));
    say(
        "  moves aimed at something: targets and where, the same marked only, what is paid and where",
    );
    for (what, [targets, marked, paid]) in sides.iter().take(25) {
        say(&format!(
            "    {:>7}  {what}: {} + {} marked, {} paid",
            moves[what],
            targets.len(),
            marked.len(),
            paid.len()
        ));
    }
    rows("moves by source", sources);
    rows("moves by target", targets);
    rows("creature kinds", kinds);
}

#[derive(Default)]
struct Seen {
    pass: usize,
    before: (usize, usize),
    stages: Vec<(usize, &'static str, usize, usize, f64)>,
    last: Option<PetriNet>,
}

/// Builds the net with a look after each stage; stops the count once a stage ends past `most` moves.
/// The most memory this process has held, in MiB (Linux).
fn peak() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    let kib: u64 = line.split_whitespace().next()?.parse().ok()?;
    Some(kib / 1024)
}

fn counted(what: &str, mine: &[Ir], theirs: &[Ir], most: usize) {
    let seen = Arc::new(Mutex::new((Seen::default(), Instant::now())));
    let held = seen.clone();
    let breath = Breath::default().looking(move |stage, net| {
        let over = {
            let mut guard = held.lock().expect("one thread");
            let (seen, clock) = &mut *guard;
            let now = (net.transitions.len(), net.kinds.len());
            if now.0 < seen.before.0 / 2 {
                seen.pass += 1;
                seen.before = (0, 0);
            }
            let spent = clock.elapsed().as_secs_f64();
            *clock = Instant::now();
            seen.stages.push((seen.pass, stage, now.0, now.1, spent));
            seen.before = now;
            if now.0 > most {
                seen.last = Some(net.clone());
            }
            now.0 > most
        };
        if over {
            raise(Stop::TooLarge(most));
        }
    });
    let started = Instant::now();
    let done = catching(|| build_short_net(mine, theirs, false, 0, Some(4 * most), &breath));
    let took = started.elapsed().as_secs_f64();
    let most_held = peak();
    let guard = seen.lock().expect("one thread");
    let seen = &guard.0;
    match &done {
        Ok(net) => say(&format!(
            "== {what}: whole, {} moves, {} kinds, {took:.1} s",
            net.transitions.len(),
            net.kinds.len()
        )),
        Err(stop) => say(&format!("== {what}: {stop:?} after {took:.1} s")),
    }
    say(&format!("== {what}: peak so far {most_held:?} MiB"));
    let (mut moves, mut kinds) = (0, 0);
    for (pass, stage, now, kinds_now, spent) in &seen.stages {
        let more = *now as i64 - moves;
        if more.abs() > 300 || *spent > 1.0 {
            say(&format!(
                "  pass {pass} {stage:<32} {more:>+8} moves -> {now:>7}  {:>+4} kinds  {spent:>6.1} s",
                *kinds_now as i64 - kinds
            ));
        }
        (moves, kinds) = (*now as i64, *kinds_now as i64);
    }
    if let Some(net) = done.as_ref().ok().or(seen.last.as_ref()) {
        table(net);
    }
    if let Ok(net) = done {
        states(what, net);
    }
}

/// What the net written for the states of a position costs: with none, with one Giver and three creatures on each side, with
/// each of them given one more.
fn states(what: &str, mut net: PetriNet) {
    let clock = Mutex::new(Instant::now());
    net.breath = Breath::default().looking(move |stage, _| {
        let mut clock = clock.lock().expect("one thread");
        say(&format!(
            "      {stage} {:.3} s",
            clock.elapsed().as_secs_f64()
        ));
        *clock = Instant::now();
    });
    let net = Arc::new(net);
    let three = [
        "Thalia, Guardian of Thraben",
        "Solitude",
        "Stoneforge Mystic",
        "Elvish Reclaimer",
        "Dryad Arbor",
        "Undermountain Adventurer",
    ];
    written(what, &net, &three);
    // the same from the net reduced to what a position may still reach: three creatures and Giver there, one of each other
    // card left in the libraries, or in the hands alone
    for (left, zone) in [("libraries", "lib"), ("hands", "hand")] {
        let clock = Instant::now();
        let position = middle(&net, &three, zone);
        let (live, _) = closure(&net, seeds(&net, [&position]));
        let less = Arc::new(pruned(&net, &live));
        say(&format!(
            "== {what}: STATES reduced to a position, cards in the {left}: {} moves of {}, in {:.3} s",
            live.len(),
            net.transitions.len(),
            clock.elapsed().as_secs_f64()
        ));
        written(&format!("{what}, reduced ({left})"), &less, &three);
    }
}

/// My turn, these creatures and Giver there, every card of both decks once in a zone.
fn middle(net: &PetriNet, there: &[&str], zone: &str) -> Marking {
    let mut marking = initial(net, "me", "main1");
    if zone == "hand" {
        for q in &net.players {
            marking.set(sym!("lib:{q}"), 0.0);
        }
    }
    for q in &net.players {
        marking = with_mana(marking, q);
        for kind in there.iter().chain(&["Giver of Runes"]) {
            let place = sym!("bf:{q}:{kind}");
            if net.has(place) {
                marking.set(place, 1.0);
            }
        }
        let start = format!("{zone}:{q}:");
        for place in net.places.keys().filter(|p| p.starts_with(&start)) {
            marking.set(*place, 1.0);
        }
    }
    marking
}

/// Which moves take the time: by what they are and how many states they name, how many, their arcs, guards and terms.
fn costs(net: &PetriNet, models: &Models, states: &[State]) {
    let memo = Memo::default();
    let mut held: BTreeMap<(Sym, usize), (usize, usize, f64)> = BTreeMap::new();
    let mut out = vec![];
    let terms = |w: Expr| w.places().len() + 1;
    for t in net.transitions.values() {
        let clock = Instant::now();
        models.write(net, t, states, &memo, &mut out);
        let spent = clock.elapsed().as_secs_f64();
        let each = spent / out.len().max(1) as f64;
        if out.is_empty() {
            held.entry((t.kind, 9)).or_default().2 += spent;
        }
        for made in out.drain(..) {
            let arcs = made.inputs.iter().chain(&made.reads).chain(&made.outputs);
            let size = arcs.map(|(_, w)| terms(*w)).sum::<usize>()
                + made.guards.iter().map(|g| terms(g.rhs)).sum::<usize>()
                + made.resets.len()
                + made.transfers.len();
            let one = held
                .entry((made.kind, RUN.find_iter(&made.id).count().min(4)))
                .or_default();
            *one = (one.0 + 1, one.1 + size, one.2 + each);
        }
    }
    let mut held: Vec<_> = held.into_iter().collect();
    held.sort_by(|a, b| b.1.2.total_cmp(&a.1.2));
    for ((kind, named), (n, size, spent)) in held.iter().take(12) {
        say(&format!(
            "        COST {kind}, {named} named: {n} moves, {size} terms, {spent:.3} s"
        ));
    }
}

fn written(what: &str, net: &Arc<PetriNet>, three: &[&str]) {
    let clock = Instant::now();
    let Some(models) = Models::new(net).map(Arc::new) else {
        return say(&format!("== {what}: no protection is given"));
    };
    let [plain, counting, taking] = models.sizes();
    say(&format!(
        "== {what}: STATES read in {:.3} s; moves that name no creature given protection {plain}, that count one {counting}, \
         that take one {taking}; peak {:?} MiB",
        clock.elapsed().as_secs_f64(),
        peak()
    ));
    let players = net.players.iter();
    let there: Vec<State> = players
        .flat_map(|q| three.iter().map(move |k| (*q, Sym::new(k))))
        .filter_map(|(q, kind)| models.plain(net, q, kind))
        .collect();
    let one: Vec<State> = there.iter().flat_map(|s| models.one_more(*s)).collect();
    let mut two: Vec<State> = one.iter().flat_map(|s| models.one_more(*s)).collect();
    two.sort_unstable();
    two.dedup();
    for (how, held) in [
        ("no state", vec![]),
        ("one protection", one),
        ("two protections", two),
    ] {
        let clock = Instant::now();
        let made = Arc::new(written_for(net, &models, &held));
        let wrote = clock.elapsed().as_secs_f64();
        let live = Live::new(made.clone());
        let ready = clock.elapsed().as_secs_f64();
        say(&format!(
            "== {what}: STATES {how}, {} creatures, {} states: {} moves, {} places, written in {wrote:.3} s, ready to play in \
             {ready:.3} s, peak {:?} MiB",
            there.len(),
            held.len(),
            live.transitions.len(),
            made.places.len(),
            peak()
        ));
        costs(net, &models, &held);
    }
}

/// Not a check: the count of what grows, for the log.
#[test]
fn what_the_net_of_two_whole_decks_holds() {
    let cards = Cards::read(FIXTURE);
    let white = [
        "Aether Vial",
        "Batterskull",
        "Flickerwisp",
        "Giver of Runes",
        "Karakas",
        "Plains",
        "Phelia, Exuberant Shepherd",
        "Recruiter of the Guard",
        "Skyclave Apparition",
        "Solitude",
        "Stoneforge Mystic",
        "Swords to Plowshares",
        "Thalia, Guardian of Thraben",
        "Wasteland",
        "White Orchid Phantom",
        "Witch Enchanter // Witch-Blessed Meadow",
        "Eiganjo, Seat of the Empire",
    ];
    let lands = [
        "Elvish Reclaimer",
        "Carnivorous Cultivator // Enroot",
        "Undermountain Adventurer",
        "Crop Rotation",
        "Life from the Loam",
        "The Naked Time",
        "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
        "Mox Diamond",
        "Shadowspear",
        "Minsc & Boo, Timeless Heroes",
        "Dryad Arbor",
        "Bojuka Bog",
        "Dark Depths",
        "Forest",
        "Mountain",
        "Sejiri Steppe",
        "Taiga",
        "Thespian's Stage",
        "Urza's Saga",
        "Wasteland",
        "Wooded Foothills",
        "Yavimaya, Cradle of Growth",
    ];
    let (white, lands) = (cards.four(&white), cards.four(&lands));
    counted("white weenie alone", &white, &[], 60_000);
    counted("red-green lands alone", &lands, &[], 60_000);
    counted(
        "white weenie against red-green lands",
        &white,
        &lands,
        200_000,
    );
}
