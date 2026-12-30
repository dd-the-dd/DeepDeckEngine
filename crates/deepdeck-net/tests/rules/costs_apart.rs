use super::*;
use deepdeck_net::constant;
use deepdeck_net::net::{Paid, merge_duplicates};

/// Exiles a card of my graveyard and draws: `paid` says whether the exile is its cost or its effect.
fn exiles(id: &str, as_cost: bool) -> Transition {
    let (me, one) = (Some(Sym::new("me")), constant(1.0));
    let (gone, exiled) = ([(Sym::new("gy:me"), one)], [(Sym::new("exile:me"), one)]);
    let mut t = Transition::new(id, "activate", me, None, "exiles a card");
    t.paid = Some(Arc::new(Paid::default()));
    if as_cost {
        t.pays(&gone, &exiled);
    } else {
        t.inputs.extend(gone);
        t.outputs.extend(exiled);
    }
    t
}

fn left(moves: [Transition; 2]) -> usize {
    let mut net = PetriNet::new(&["me", "opponent"]);
    for place in ["gy:me", "exile:me"] {
        net.place(place, "zone", Some(Sym::new("me")));
    }
    moves.into_iter().for_each(|t| {
        net.add(t);
    });
    merge_duplicates(&mut net);
    net.transitions.iter().count()
}

#[test]
fn moves_that_pay_for_what_the_other_does_stay_two() {
    // the same arcs, but a counter leaves one with its card exiled and the other with nothing done
    assert_eq!(left([exiles("a", true), exiles("b", false)]), 2);
    assert_eq!(left([exiles("a", true), exiles("b", true)]), 1);
}
