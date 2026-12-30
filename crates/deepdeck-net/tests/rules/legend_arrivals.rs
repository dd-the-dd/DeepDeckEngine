use super::*;
use deepdeck_net::Set;
use deepdeck_net::build::core::Builder;

/// One build, with the moves of these arrivals written whatever the other moves do: the net, the arrivals it wrote no
/// move for, and those of them that were missing.
fn one_build(deck: &[Ir], marks: &Set<Sym>) -> (PetriNet, Set<Sym>, Set<Sym>) {
    let mut builder = Builder::new(deck, deck, false, None, 0, None);
    builder.legend_marks = marks.clone();
    let net = builder.build();
    (net, builder.legend_skipped, builder.legend_missed)
}

#[test]
fn the_net_is_the_one_with_the_moves_of_every_arrival() {
    let mut skipped_in_all = 0;
    for text in [
        include_str!("../fixtures/free_spells_ir.json"),
        include_str!("../fixtures/escape_ir.json"),
        include_str!("../fixtures/graveyard_permission_ir.json"),
        include_str!("../fixtures/may_put_from_hand_ir.json"),
        include_str!("../fixtures/mana_condition_ir.json"),
        include_str!("../fixtures/optional_actions_ir.json"),
    ] {
        let deck = Cards::read(text).four_of_all();
        let mut marks = Set::default();
        let (mut net, mut skipped, mut missed) = one_build(&deck, &marks);
        while !missed.is_empty() {
            marks.extend(missed);
            (net, skipped, missed) = one_build(&deck, &marks);
        }
        skipped_in_all += skipped.len();
        marks.extend(skipped);
        let (whole, left, _) = one_build(&deck, &marks);
        assert!(left.is_empty(), "{left:?}");
        assert!(
            net.to_ir().json(false) == whole.to_ir().json(false),
            "{} moves and {} with every arrival written",
            net.transitions.len(),
            whole.transitions.len()
        );
    }
    assert!(skipped_in_all > 0);
}
