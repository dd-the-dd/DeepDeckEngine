//! A spell cast for {0} when something happened this turn (CR 118.9): free then, and only then, as in the Engine.

use super::lasting::{Scene, deck, has, idle, option_of, same, same_after};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SCULPT: Printed = (
    "Mind Sculpt",
    "Sorcery",
    "{1}{U}",
    "",
    "Target opponent mills seven cards.",
);
const RAVENOUS: Printed = (
    "Ravenous Trap",
    "Instant — Trap",
    "{2}{B}{B}",
    "",
    "If an opponent had three or more cards put into their graveyard from anywhere this turn, you may pay {0} rather than pay this spell's mana cost.\nExile target player's graveyard.",
);
const SUMMONING: Printed = (
    "Summoning Trap",
    "Instant — Trap",
    "{4}{G}{G}",
    "",
    "If a creature spell you cast this turn was countered by a spell or ability an opponent controlled, you may pay {0} rather than pay this spell's mana cost.\nLook at the top seven cards of your library. You may put a creature card from among them onto the battlefield. Put the rest on the bottom of your library in any order.",
);
const COUNTERSPELL: Printed = (
    "Counterspell",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell.",
);

#[test]
fn ravenous_trap_once_three_cards_are_in_their_graveyard() {
    let table = Table::new(&deck(&[SCULPT, RAVENOUS]), &deck(&[BEARS]));
    let scene = Scene {
        pool: &["U", "U"],
        hand: &[SCULPT.0, RAVENOUS.0],
        ..Scene::default()
    };
    assert!(!has(&same(&table, &scene), "cast Ravenous Trap"));
    assert!(has(
        &same_after(&table, &scene, SCULPT.0),
        "cast Ravenous Trap"
    ));
    // the net's own mill lets it too
    let start = table.marking(&table.placed(&scene.position()), "me");
    let moves = table.net.enabled_transitions(&start);
    let mill = moves
        .iter()
        .find(|t| t.is("cast") && t.card == Some(SCULPT.0.into()))
        .expect("it mills");
    let after = table.net.resolve_held(&table.net.fire(&start, mill));
    assert!(has(&allowed(&table.net, &after), "cast Ravenous Trap"));
}

#[test]
fn summoning_trap_once_a_creature_spell_of_mine_is_countered() {
    let table = Table::new(&deck(&[BEARS, SUMMONING]), &deck(&[COUNTERSPELL]));
    let mut position = Scene {
        pool: &["G", "G"],
        hand: &[BEARS.0, SUMMONING.0],
        ..Scene::default()
    }
    .position();
    position["players"][1]["hand"] = json!([{"definitionId": COUNTERSPELL.0}]);
    position["players"][1]["manaPool"] = json!(["U", "U"]);
    for countered in [false, true] {
        let mut cast = false;
        let (state, request) = table.play(&position, |state, request| {
            if request.kind != DecisionKind::Priority {
                return Some(0);
            }
            if request.player_id != "me" {
                let answer = option_of(state, request, COUNTERSPELL.0);
                return Some(answer.filter(|_| countered).unwrap_or(idle(request)));
            }
            if !cast {
                cast = true;
                return Some(option_of(state, request, BEARS.0).expect("it is cast"));
            }
            (!state.stack.is_empty()).then(|| idle(request))
        });
        let engine = offered(&state, &request);
        let net = allowed(&table.net, &table.marking(&state, "me"));
        assert_eq!(net, engine, "countered: {countered}");
        assert_eq!(has(&engine, "cast Summoning Trap"), countered);
    }
}
