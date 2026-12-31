//! A spell paid with cards of its player's hand (Force of Will: a blue card and 1 life): only the cards the cost accepts
//! pay for it, whoever casts it. The Engine says which ones.

use super::lasting::{Scene, deck, idle, option_of};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const SCULPT: Printed = (
    "Mind Sculpt",
    "Sorcery",
    "{1}{U}",
    "",
    "Target opponent mills seven cards.",
);
const OGRE: Printed = ("Gray Ogre", "Creature — Ogre", "{2}{R}", "2/2", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const RATS: Printed = ("Dross Rats", "Creature — Rat", "{B}", "1/1", "");
const FORCE: Printed = (
    "Force of Will",
    "Instant",
    "{3}{U}{U}",
    "",
    "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
);
const NEGATION: Printed = (
    "Force of Negation",
    "Instant",
    "{1}{U}{U}",
    "",
    "If it's not your turn, you may exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target noncreature spell. If that spell is countered this way, exile it instead of putting it into its owner's graveyard.",
);
const VIGOR: Printed = (
    "Force of Vigor",
    "Instant",
    "{2}{G}{G}",
    "",
    "If it's not your turn, you may exile a green card from your hand rather than pay this spell's mana cost.\nDestroy up to two target artifacts and/or enchantments.",
);
const SPIKE: Printed = (
    "Soul Spike",
    "Instant",
    "{5}{B}{B}",
    "",
    "You may exile two black cards from your hand rather than pay this spell's mana cost.\nSoul Spike deals 4 damage to any target and you gain 4 life.",
);

/// I cast a sorcery; the opponent, with no mana, holds these cards: whether the Engine and the net let it cast the first
/// one, then whether the net does when it is the only one shown.
fn answers(table: &Table, hand: &[&str]) -> [bool; 3] {
    let mut position = Scene {
        pool: &["U", "U"],
        hand: &[SCULPT.0],
        ..Scene::default()
    }
    .position();
    let named = hand.iter().map(|c| json!({"definitionId": c}));
    position["players"][1]["hand"] = named.collect();
    let mut cast = false;
    let (state, request) = table.play(&position, |state, request| {
        if request.kind != DecisionKind::Priority {
            return Some(0);
        }
        if request.player_id != "me" {
            return state.stack.is_empty().then(|| idle(request));
        }
        if !cast {
            cast = true;
            return Some(option_of(state, request, SCULPT.0).expect("it is cast"));
        }
        Some(idle(request))
    });
    let engine = offered(&state, &request).contains(&format!("cast {}", hand[0]));
    let shown = table.marking(&state, "me");
    let mut hidden = shown.clone();
    for card in hand {
        hidden.set(sym!("hand:opponent:{card}"), 0.0);
    }
    hidden.set(sym!("hand:opponent:{}", hand[0]), 1.0);
    let net = |marking: &Marking| {
        let moves = table.net.transitions.all().into_iter();
        let mut casts = moves.filter(|t| {
            t.is("cast") && t.side == Some("opponent".into()) && t.card == Some(hand[0].into())
        });
        casts.any(|t| table.net.enabled(marking, &t))
    };
    let may = net(&hidden);
    // hidden cards known to pay for nothing do not
    hidden.set("unfit:opponent".into(), hand.len() as f64 - 1.0);
    assert!(!net(&hidden), "{hand:?}");
    [engine, net(&shown), may]
}

#[test]
fn only_the_cards_its_cost_accepts_pay_for_a_spell() {
    let cards = [FORCE, NEGATION, VIGOR, SPIKE, SCULPT, OGRE, BEARS, RATS];
    let table = Table::new(&deck(&[SCULPT, OGRE]), &deck(&cards));
    let [blue, red, green, black] = [SCULPT.0, OGRE.0, BEARS.0, RATS.0];
    // the hand, whether it pays when shown, and when the other cards are not named
    let hands: &[(&[&str], bool, bool)] = &[
        (&[FORCE.0], false, false),
        (&[FORCE.0, red], false, true),
        (&[FORCE.0, red, green], false, true),
        (&[FORCE.0, blue], true, true),
        (&[FORCE.0, FORCE.0], true, true),
        (&[NEGATION.0, red], false, true),
        (&[NEGATION.0, red, blue], true, true),
        (&[VIGOR.0, blue], false, true),
        (&[VIGOR.0, green], true, true),
        (&[SPIKE.0, black], false, false),
        (&[SPIKE.0, black, red], false, true),
        (&[SPIKE.0, black, black], true, true),
    ];
    for (hand, pays, may) in hands {
        assert_eq!(answers(&table, hand), [*pays, *pays, *may], "{hand:?}");
    }
}
