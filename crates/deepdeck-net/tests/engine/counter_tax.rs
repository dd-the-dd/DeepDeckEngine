//! "Counter it unless that player pays {1}" is {1} more for whoever wants the spell to resolve: the net casts it when the Engine
//! lets it resolve, for the same mana.

use super::lasting::{Scene, deck, idle, option_of};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const STUBBORN: Printed = (
    "Great Sable Stag",
    "Creature — Elk",
    "{1}{G}{G}",
    "3/3",
    "This spell can't be countered.\\nProtection from blue and from black",
);
const CHANCELLOR: Printed = (
    "Chancellor of the Annex",
    "Creature — Phyrexian Angel",
    "{4}{W}{W}{W}",
    "5/6",
    "You may reveal this card from your opening hand. If you do, when each opponent casts their first spell of the game, counter that spell unless that player pays {1}.\nFlying\nWhenever an opponent casts a spell, counter it unless that player pays {1}.",
);

/// The mana left each time the spell resolves, whatever I choose, and in the net.
fn left(spell: Printed, mana: usize, angels: usize) -> BTreeSet<Vec<String>> {
    let table = Table::new(&deck(&[spell]), &deck(&[CHANCELLOR]));
    let foes = (0..angels).map(|n| at(CHANCELLOR.0, json!({"localId": format!("angel {n}")})));
    let pool = vec!["G"; mana];
    let position = Scene {
        pool: &pool,
        hand: &[spell.0],
        foes: foes.collect(),
        ..Scene::default()
    }
    .position();
    let places = ["mana:me", "creatures:me", "hand:me"];
    let start = table.marking(&table.placed(&position), "me");
    let mut engine = BTreeSet::new();
    for last in [false, true] {
        let mut cast = false;
        let (state, _) = table.play(&position, |state, request| {
            if request.kind != DecisionKind::Priority {
                return Some(if last { request.options.len() - 1 } else { 0 });
            }
            if request.player_id != "me" {
                return Some(idle(request));
            }
            if !cast {
                cast = true;
                return Some(option_of(state, request, spell.0).expect("it is cast"));
            }
            (!state.stack.is_empty()).then(|| idle(request))
        });
        if state.players[0].battlefield.len() == 1 {
            engine.insert(held(&table.marking(&state, "me"), &places));
        }
    }
    let moves = table.net.enabled_transitions(&start).into_iter();
    let net: BTreeSet<_> = moves
        .filter(|t| t.is("cast") && t.card == Some(spell.0.into()))
        .map(|t| {
            held(
                &table.net.resolve_held(&table.net.fire(&start, &t)),
                &places,
            )
        })
        .collect();
    assert_eq!(net, engine, "{}, {mana} mana, {angels} angels", spell.0);
    net
}

#[test]
fn a_spell_costs_one_more_under_chancellor_of_the_annex() {
    assert_eq!(left(BEARS, 2, 0).len(), 1);
    assert_eq!(left(BEARS, 2, 1).len(), 0);
    assert_eq!(left(BEARS, 3, 1).len(), 1);
    // each one asks its own
    assert_eq!(left(BEARS, 3, 2).len(), 0);
    assert_eq!(left(BEARS, 4, 2).len(), 1);
}
#[test]
fn a_spell_that_cannot_be_countered_owes_nothing() {
    assert_eq!(left(STUBBORN, 3, 1).len(), 1);
}
