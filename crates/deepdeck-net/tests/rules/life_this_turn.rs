use super::*;

const WURM: &str = "Voracious Wurm";
const ALCHEMIST: &str = "Accomplished Alchemist";
const STRIKER: &str = "Thornfist Striker";
const FATE: &str = "Foolish Fate";

fn cards() -> Cards {
    Cards::read(include_str!("../fixtures/life_this_turn_ir.json")).with(creature("Bear", "4"))
}

fn net() -> Live {
    let deck = cards().four(&[
        "Withering Curse",
        "Haliya, Guided by Light",
        WURM,
        ALCHEMIST,
        STRIKER,
        "Bear",
    ]);
    built(&deck, &deck)
}

/// `gained` life gained this turn, after `before` earlier in the game.
fn position(net: &Live, side: &str, gained: i32, before: i32) -> Marking {
    put!(with_mana(initial(net, side, "main1"), side); "lifeGained:{side}" => gained + before, "gainedAtTurn:{side}" => before)
}

fn board(marking: Marking, side: &str, card: &str) -> Marking {
    put!(marking; "bf:{side}:{card}" => 1, "creatures:{side}" => 1, "perms:{side}" => 1)
}

fn cast(net: &Live, marking: Marking, side: &str, card: &str) -> Marking {
    let marking = net.settle(&put!(marking; "hand:{side}" => 1, "hand:{side}:{card}" => 1));
    resolved(
        net,
        &go(net, &marking, &moves(net, &marking, "cast", side, card)[0]),
    )
}

#[test]
fn an_effect_only_once_life_was_gained() {
    // "destroy target creature. If you gained life this turn, that creature's controller loses 3 life"
    let deck = cards().four(&[FATE, "Bear"]);
    let net = built(&deck, &deck);
    for (side, foe) in SEATS {
        for (gained, before, lost) in [(0, 0, 0.0), (0, 5, 0.0), (1, 0, 3.0), (2, 5, 3.0)] {
            let after = cast(
                &net,
                board(position(&net, side, gained, before), foe, "Bear"),
                side,
                FATE,
            );
            assert_eq!(
                after.at(sym!("lifeLost:{foe}")),
                lost,
                "{gained} after {before}"
            );
        }
    }
}

#[test]
fn a_creature_enters_with_the_life_gained() {
    let net = net();
    for (side, _) in SEATS {
        for (gained, before) in [(3, 0), (2, 4), (0, 4)] {
            let after = cast(&net, position(&net, side, gained, before), side, WURM);
            let size = f64::from(gained);
            assert_eq!(
                (
                    after.at(sym!("boost:{side}:{WURM}")),
                    after.at(sym!("tough:{side}:{WURM}"))
                ),
                (size, size)
            );
        }
    }
}

#[test]
fn as_much_mana_as_life_gained() {
    let net = net();
    for (side, _) in SEATS {
        for (gained, before) in [(3, 0), (2, 4)] {
            let marking = net.settle(&board(
                position(&net, side, gained, before),
                side,
                ALCHEMIST,
            ));
            let mana = sym!("mana:{side}");
            let mut ways = moves(&net, &marking, "mana", side, ALCHEMIST);
            ways.retain(|t| t.told("ability").num() == Some(1.0));
            assert!(!ways.is_empty());
            assert!(ways.iter().all(|t| net.fire(&marking, t).at(mana) - marking.at(mana) == f64::from(gained)));
        }
    }
}

#[test]
fn a_static_as_long_as_life_was_gained() {
    let net = net();
    for (side, _) in SEATS {
        for (gained, before, on) in [(1, 0, true), (0, 3, false)] {
            let marking = net.settle(&board(position(&net, side, gained, before), side, STRIKER));
            assert_eq!(
                !held(&marking, &format!("on:{side}:{STRIKER}")).is_empty(),
                on
            );
        }
    }
}

#[test]
fn the_count_starts_again_each_turn() {
    let net = net();
    for (side, _) in SEATS {
        let marking = position(&net, side, 3, 0);
        let kept = sym!("gainedAtTurn:{side}");
        let turn = net
            .transitions
            .values()
            .find(|t| t.is("pass") && gives(t, kept))
            .expect("the end of the turn");
        let mut after = marking.clone();
        turn.resets.iter().for_each(|p| after.set(*p, 0.0));
        turn.outputs
            .iter()
            .for_each(|(p, w)| after.add(*p, w.value(&marking)));
        assert_eq!(after.at(sym!("lifeGained:{side}")), after.at(kept));
    }
}

#[test]
fn nothing_of_it_is_left_unread() {
    let left = |k: &Sym| {
        k.contains("lifeGained") || *k == "staticCondition:compare" || *k == "condition:compare"
    };
    assert!(!net().unclassified.keys().any(left));
}
