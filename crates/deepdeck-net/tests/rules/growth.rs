//! A net that grows by creature states (`shields::grow`) against the one written for all of them at once: the same moves in
//! the same order, the same tables, and the same play, bit for bit.

use super::protections::{FIXTURE, coloured, storm};
use super::*;
use deepdeck_net::build::builder::build_short_net;
use deepdeck_net::prune::Pruned;
use deepdeck_net::relax::Relaxation;
use deepdeck_net::shields::{Models, State, written_for};
use deepdeck_net::stop::catching;

/// Every table of a net but its moves, in order, as text.
fn tables(net: &PetriNet) -> String {
    let mut bare = net.clone();
    bare.transitions = deepdeck_net::moves::Moves::default();
    (bare.states, bare.full) = (None, None);
    format!("{bare:?}")
}

fn same_net(what: &str, grown: &PetriNet, whole: &PetriNet) {
    let (a, b) = (&grown.transitions, &whole.transitions);
    assert_eq!(a.len(), b.len(), "{what}: moves");
    for (n, (one, other)) in a.values().zip(b.values()).enumerate() {
        assert_eq!(one, other, "{what}: move {n}");
        assert_eq!(a.index_of(one.id), Some(n), "{what}: {}", one.id);
        assert!(Arc::ptr_eq(a.at(n), one), "{what}: {}", one.id);
    }
    assert!(tables(grown) == tables(whole), "{what}: the tables");
    let numbers = |net: &PetriNet| format!("{:?}", net.transitions.numbers);
    assert!(numbers(grown) == numbers(whole), "{what}: the numbers");
}

/// The places and what they hold, in order, to the bit.
fn bits(marking: &Marking) -> Vec<(Sym, u64)> {
    marking.iter().map(|(p, n)| (p, n.to_bits())).collect()
}

/// Both nets play the same moves from `start`: what each may do, does and leaves. How many moves were played.
fn same_play(what: &str, grown: &Live, whole: &Live, start: &Marking, mut seed: u64) -> usize {
    let mut at = (start.clone(), start.clone());
    for step in 0..60 {
        let done = catching(|| {
            let (a, b) = (grown.settle(&at.0), whole.settle(&at.1));
            assert_eq!(bits(&a), bits(&b), "{what}, step {step}: settled");
            let (mine, theirs) = (grown.enabled_transitions(&a), whole.enabled_transitions(&b));
            assert_eq!(mine, theirs, "{what}, step {step}: what may be played");
            if mine.is_empty() {
                return None;
            }
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let n = (seed >> 33) as usize % mine.len();
            let after = (grown.fire(&a, &mine[n]), whole.fire(&b, &theirs[n]));
            assert_eq!(bits(&after.0), bits(&after.1), "{what}: {}", mine[n].id);
            Some(after)
        });
        match done {
            Ok(Some(after)) => at = after,
            // (nothing left to do, or a state neither net has)
            _ => return step,
        }
    }
    60
}

/// Two of each creature in play, one of them protected, each other card in hand, and all the mana.
fn board(net: &PetriNet, models: &Models, states: &[State]) -> Marking {
    let mut marking = initial(net, "me", "main1");
    for side in ["me", "opponent"] {
        marking = with_mana(marking, side);
        let mut held = 0.0;
        for place in net.places.keys() {
            let hand = format!("hand:{side}:");
            if let Some(card) = place.strip_prefix(hand.as_str())
                && !card.contains(':')
            {
                marking.set(*place, 1.0);
                held += 1.0;
            }
        }
        marking.set(sym!("hand:{side}"), held);
        let mut creatures = 0.0;
        for (of, kind) in net.kinds.keys() {
            let place = sym!("bf:{side}:{kind}");
            if of.as_str() == side && net.has(place) && !kind.contains('+') {
                marking.set(place, 2.0);
                creatures += 2.0;
            }
        }
        for state in states.iter().step_by(3) {
            let place = sym!("bf:{side}:{}", models.name(*state));
            if models.side(*state).as_str() == side && net.has(place) {
                marking.set(place, 1.0);
                creatures += 1.0;
            }
        }
        marking.set(sym!("creatures:{side}"), creatures);
        marking.set(sym!("perms:{side}"), creatures);
    }
    marking
}

#[test]
fn a_net_grown_by_states_is_the_one_written_for_them_all() {
    let cards = Cards::read(FIXTURE)
        .with(coloured("Bear", "{G}", "G", "2"))
        .with(coloured("Ogre", "{R}", "R", "3"));
    let both = cards.four(&["Giver of Runes", "Bear", "Plains"]);
    let armed = cards.four(&["Giver of Runes", "Shadowspear", "Plains"]);
    let fights = cards.four(&["Ogre", "Mountain"]);
    let removal = cards.four(&[
        "Swords to Plowshares",
        "Thalia, Guardian of Thraben",
        "Plains",
    ]);
    let mut sweep = cards.four(&["Bear", "Mountain"]);
    sweep.extend(vec![storm(); 4]);
    let mut played = 0;
    // (how often a kernel with rows left behind was compared, and how often one was written from the start again)
    let (mut holed, mut again) = (0, 0);
    for (what, mine, theirs, most) in [
        ("both sides", &both, &both, 1),
        ("two protections, an equipment", &armed, &fights, 2),
        ("a tax and removal", &both, &removal, 1),
        ("damage to each creature", &both, &sweep, 1),
    ] {
        let short = build_short_net(mine, theirs, false, 0, None, &Breath::default());
        let short = Arc::new(short);
        let models = Arc::new(Models::new(&short).expect("a protection is given"));
        let states = models.every(most);
        let backward: Vec<State> = states.iter().rev().copied().collect();
        // (each order one state at a time; the net is compared with the one written for as many at a few of the steps)
        for (order, states) in [("in order", &states), ("backward", &backward)] {
            let mut grown = Live::new(short.clone());
            let every = states.len().div_ceil(3);
            for n in 1..=states.len() {
                let before = grown.lost();
                grown = grown.grown_with(&states[n - 1..n]);
                again += usize::from(before > 0 && grown.lost() == 0);
                if n % every > 0 && n < states.len() {
                    continue;
                }
                // (with those the play of the last look met and had no moves for)
                let held = grown
                    .net()
                    .states
                    .as_ref()
                    .expect("its states")
                    .held
                    .clone();
                assert!(states[..n].iter().all(|s| held.contains(s)));
                let what = format!("{what}, {order}, {} states", held.len());
                let whole = Live::new(Arc::new(written_for(&short, &models, &held)));
                same_net(&what, grown.net(), whole.net());
                holed += usize::from(grown.lost() > 0);
                let start = board(whole.net(), &models, &held);
                for seed in 0..4 {
                    played += same_play(&what, &grown, &whole, &start, seed);
                }
                // what reads the kernel's order: the relaxed count, and the net pruned to a position
                let relaxed = |net: &Live| {
                    let read = Relaxation::new(net.net().clone(), "me".into(), true);
                    format!("{:?}", read.evaluate(&start, true))
                };
                assert_eq!(relaxed(&grown), relaxed(&whole), "{what}: relaxed");
                let pruned = |net: &Live| Pruned::new(net.net(), [&start], false).net;
                let (one, other) = (pruned(&grown), pruned(&whole));
                same_net(&format!("{what}, pruned"), one.net(), other.net());
                played += same_play(&what, &one, &other, &start, 9);
            }
        }
    }
    assert!(played > 500, "only {played} moves were compared");
    assert!(
        holed > 0 && again > 0,
        "{holed} with rows left behind, {again} written again"
    );
}

/// A move listed before the net grew, and written again since, is refused with its name; one that did not change is played.
#[test]
fn a_move_listed_before_a_change_is_refused() {
    let cards = Cards::read(FIXTURE).with(coloured("Bear", "{G}", "G", "2"));
    let mine = cards.four(&["Giver of Runes", "Bear", "Plains"]);
    let short = Arc::new(build_short_net(
        &mine,
        &mine,
        false,
        0,
        None,
        &Breath::default(),
    ));
    let models = Models::new(&short).expect("a protection is given");
    let before = Live::new(short);
    let grown = before.grown_with(&models.every(1));
    let start = initial(before.net(), "me", "main1");
    let (mut same, mut refused) = (0, 0);
    for t in before.net().transitions.values() {
        let now = grown.net().transitions.listed(t.id).expect("it stays");
        let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            grown.enabled(&start, t);
        }));
        assert_eq!(asked.is_err(), !Arc::ptr_eq(t, now), "{}", t.id);
        if asked.is_err() {
            refused += 1;
        } else {
            same += 1;
        }
    }
    assert!(
        same > refused && refused > 0,
        "{same} kept, {refused} refused"
    );
}

/// The same of a move of a larger number than those written: it is made from the last ones, which a tax by a creature given
/// protection changes.
#[test]
fn a_larger_number_made_before_a_change_is_refused() {
    let x = ir!({"decisionId": "xValue", "kind": "decisionResult"});
    let gain = ir!({"kind": "gainLife", "amount": x, "player": ir!({"kind": "controllerOf", "object": ir!({"kind": "self"})})});
    let rule =
        ir!({"kind": "spellAbility", "source": ir!({"kind": "self"}), "effects": vec![gain]});
    let stream =
        ir!({"name": "Stream", "typeLine": "Sorcery", "manaCost": "{X}{G}", "rules": vec![rule]});
    let cards = Cards::read(FIXTURE).with(stream);
    let mine = cards.four(&["Stream"]);
    let theirs = cards.four(&["Giver of Runes", "Thalia, Guardian of Thraben"]);
    let short = build_short_net(&mine, &theirs, false, 0, None, &Breath::default());
    let short = Arc::new(short);
    let models = Models::new(&short).expect("a protection is given");
    let before = Live::new(short);
    let grown = before.grown_with(&models.every(1));
    let start = initial(before.net(), "me", "main1");
    let numbers = |net: &Live| net.net().transitions.numbers.clone().expect("a number");
    let (old, new) = (numbers(&before), numbers(&grown));
    assert!(!old.families.is_empty(), "no number without a maximum");
    for family in old.families.values() {
        let t = old.larger(&family.last).next().expect("a larger number");
        let now = new.make(t.id).expect("the same number");
        assert_ne!(t, now, "the tax changes it");
        assert!(before.net().transitions.listed(t.id).is_none(), "{}", t.id);
        let asked = |t: &Transition| {
            let ask = std::panic::AssertUnwindSafe(|| grown.enabled(&start, t));
            std::panic::catch_unwind(ask).is_err()
        };
        assert!(asked(&t), "{}", t.id);
        assert!(!asked(&now), "{}", now.id);
        let paid = grown.net().transitions.payments(&t);
        assert!(
            paid.iter().all(|t| !asked(t)),
            "{}: the payments of now",
            t.id
        );
    }
}
