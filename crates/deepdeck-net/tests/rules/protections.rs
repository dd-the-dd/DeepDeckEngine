//! Protections given until end of turn: one model kind in the net, the moves of a protected creature written on demand
//! (`deepdeck_net::shields`). The proof: the same moves as the net with a kind for each set of protections.

use super::same_moves::{compare, letters};
use super::{Cards, basic, creature};
use deepdeck_net::build::builder::{build_petri_net, build_short_net, build_written_net};
use deepdeck_net::shields::{Models, written_for};
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Sym, Transition, ir};
use std::sync::Arc;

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
