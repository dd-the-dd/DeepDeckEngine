//! Costs the net used to leave unpaid: waterbend, where my artifacts and creatures help (CR 701.67a), a creature exiled for
//! mana, and mana kept until the end of the turn.

use super::damage_watchers::ASCENSION;
use super::lasting::{Scene, deck, has, idle, option_of, same};
use super::*;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};

const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const ICEBERG: Printed = (
    "Aang's Iceberg",
    "Enchantment",
    "{2}{W}",
    "",
    "Flash\nWhen this enchantment enters, exile up to one other target nonland permanent until this enchantment leaves the battlefield.\nWaterbend {3}: Sacrifice this enchantment. If you do, scry 2. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)",
);
const SUBMERSIBLE: Printed = (
    "Invasion Submersible",
    "Artifact — Vehicle",
    "{2}{U}",
    "0/0",
    "When this Vehicle enters, return up to one other target nonland permanent to its owner's hand.\nExhaust — Waterbend {3}: This Vehicle becomes an artifact creature. Put three +1/+1 counters on it. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}. Activate each exhaust ability only once.)",
);
const RELIC: Printed = ("Darksteel Relic", "Artifact", "{0}", "", "Indestructible");

/// Whether it is activated with these helpers, one summoning sick, and this mana: the Engine's answer, the net's the same.
fn waterbends(card: Printed, bears: usize, relics: usize, pool: &[&str]) -> bool {
    let table = Table::new(&deck(&[card, BEARS, RELIC]), &deck(&[BEARS]));
    let mut mine = vec![at(card.0, json!({}))];
    mine.extend((0..bears).map(|n| {
        at(
            BEARS.0,
            json!({"localId": format!("bears {n}"), "enteredThisTurn": n == 0}),
        )
    }));
    mine.extend((0..relics).map(|n| at(RELIC.0, json!({"localId": format!("relic {n}")}))));
    let scene = Scene {
        pool,
        mine,
        ..Scene::default()
    };
    has(&same(&table, &scene), &format!("activate {}", card.0))
}

#[test]
fn aangs_iceberg() {
    assert!(!waterbends(ICEBERG, 0, 0, &[]));
    assert!(!waterbends(ICEBERG, 2, 0, &[]));
    assert!(waterbends(ICEBERG, 3, 0, &[]));
    assert!(waterbends(ICEBERG, 1, 1, &["W"]));
    assert!(waterbends(ICEBERG, 0, 0, &["W", "W", "W"]));
}
#[test]
fn invasion_submersible() {
    assert!(!waterbends(SUBMERSIBLE, 1, 0, &[]));
    assert!(waterbends(SUBMERSIBLE, 3, 0, &[]));
}
#[test]
fn waterbender_ascension() {
    assert!(!waterbends(ASCENSION, 3, 0, &[]));
    assert!(waterbends(ASCENSION, 2, 2, &[]));
}

const FOOD_CHAIN: Printed = (
    "Food Chain",
    "Enchantment",
    "{2}{G}",
    "",
    "Exile a creature you control: Add X mana of any one color, where X is 1 plus the exiled creature's mana value. Spend this mana only to cast creature spells.",
);
#[test]
fn food_chain_exiles_a_creature_for_its_mana_value_and_one() {
    let table = Table::new(&deck(&[FOOD_CHAIN, BEARS]), &deck(&[BEARS]));
    let places = ["mana:me", "creatures:me", "perms:me", "exile:me", "gy:me"];
    let with = |mine: Vec<Value>| {
        Scene {
            mine,
            hand: &[BEARS.0],
            ..Scene::default()
        }
        .position()
    };
    let position = with(vec![at(FOOD_CHAIN.0, json!({})), at(BEARS.0, json!({}))]);
    let mut start = None;
    let mut used = false;
    let (state, _) = table.play(&position, |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(idle(request));
        }
        if !used {
            used = true;
            start = Some(table.marking(state, "me"));
            return Some(option_of(state, request, FOOD_CHAIN.0).expect("it may be used"));
        }
        None
    });
    let engine = held(&table.marking(&state, "me"), &places);
    assert_eq!(engine[0], "mana:me=3");
    let start = start.expect("my priority");
    let chain = |marking: &Marking| -> BTreeSet<Vec<String>> {
        let moves = table.net.enabled_transitions(marking).into_iter();
        moves
            .filter(|t| t.is("mana") && t.card == Some(FOOD_CHAIN.0.into()))
            .map(|t| {
                held(
                    &table.net.resolve_held(&table.net.fire(marking, &t)),
                    &places,
                )
            })
            .collect()
    };
    assert_eq!(chain(&start), BTreeSet::from([engine]));
    // no creature, no mana
    let alone = with(vec![at(FOOD_CHAIN.0, json!({}))]);
    assert!(chain(&table.marking(&table.placed(&alone), "me")).is_empty());
}

const AGNI_KAI: Printed = (
    "The Last Agni Kai",
    "Instant",
    "{1}{R}",
    "",
    "Target creature you control fights target creature an opponent controls. If the creature the opponent controls is dealt excess damage this way, add that much {R}.\nUntil end of turn, you don't lose unspent red mana as steps and phases end.",
);
#[test]
fn red_mana_stays_after_the_last_agni_kai() {
    let table = Table::new(&deck(&[AGNI_KAI, BEARS]), &deck(&[BEARS]));
    let position = Scene {
        pool: &["R", "R", "R", "G"],
        hand: &[AGNI_KAI.0],
        // (a land: the Engine gives no priority to a player who can do nothing)
        mine: vec![at(BEARS.0, json!({})), at("Swamp", json!({}))],
        foes: vec![at(BEARS.0, json!({"localId": "their bears"}))],
        ..Scene::default()
    }
    .position();
    let places = ["mana:me:R", "mana:me:G", "mana:me"];
    let mut cast = false;
    let mut before = None;
    let (state, _) = table.play(&position, |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(idle(request));
        }
        if !cast {
            cast = true;
            return Some(option_of(state, request, AGNI_KAI.0).expect("it is cast"));
        }
        if state.stack.is_empty() && state.step == GameStep::PrecombatMain {
            before = Some(table.marking(state, "me"));
        }
        (state.step == GameStep::PrecombatMain).then(|| idle(request))
    });
    let before = before.expect("my main phase");
    let engine = held(&table.marking(&state, "me"), &places);
    assert_ne!(engine[0], "mana:me:R=0");
    let pass = table.net.transitions.need("pass:me:main1".into());
    let net = table.net.settle(&table.net.fire(&before, &pass));
    assert_eq!(held(&net, &places), engine);
}
