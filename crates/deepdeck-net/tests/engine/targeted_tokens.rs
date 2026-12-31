//! "Target player creates X tokens": the one player chosen gets them (CR 115.1), and each of two "target player" of a modal
//! spell is chosen apart.

use super::*;

const SUMMONS: Printed = (
    "Shared Summons",
    "Sorcery",
    "{X}{G}",
    "",
    "Choose two —\n• Target player creates X 1/1 green Elf creature tokens.\n• Target player draws a card.\n• You gain 2 life.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// The tokens and the cards each player gets from a move: (mine, the opponent's, my draws, the opponent's).
fn given(t: &deepdeck_net::Transition) -> (f64, f64, f64, f64) {
    let of = |front: &str| -> f64 {
        let there = t.outputs.iter().filter(|(p, _)| p.starts_with(front));
        there
            .map(|(_, w)| w.constant().expect("a number is chosen"))
            .sum()
    };
    (
        of("new:me:"),
        of("new:opponent:"),
        of("drawReq:me"),
        of("drawReq:opponent"),
    )
}

#[test]
fn each_player_chosen_gets_what_is_aimed_at_them() {
    let table = Table::new(&[SUMMONS, FOREST], &[FOREST]);
    let of_modes = |modes: &str| -> Vec<(f64, f64, f64, f64)> {
        let id = format!("cast:me:Shared Summons#{modes}:n2");
        let moves = table.net().transitions.all().into_iter();
        let mut found: Vec<_> = moves
            .filter(|t| t.id.starts_with(&id))
            .map(|t| given(&t))
            .collect();
        found.sort_by(|a, b| a.partial_cmp(b).expect("numbers"));
        found
    };
    assert_eq!(
        of_modes("mode1+mode2"),
        [
            (0.0, 2.0, 0.0, 1.0),
            (0.0, 2.0, 1.0, 0.0),
            (2.0, 0.0, 0.0, 1.0),
            (2.0, 0.0, 1.0, 0.0),
        ]
    );
    let alone = [(0.0, 2.0, 0.0, 0.0), (2.0, 0.0, 0.0, 0.0)];
    assert_eq!(of_modes("mode1+mode3"), alone);
}
