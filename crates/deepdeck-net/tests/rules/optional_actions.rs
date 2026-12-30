//! "You may ... If you do": each way its player has to do it is a transition of its own.

use super::*;

const NECRO: &str = "Necrodominance";
const FABLE: &str = "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki";

fn cards() -> Cards {
    Cards::read(include_str!("../fixtures/optional_actions_ir.json"))
}

fn net() -> Live {
    let deck = cards()
        .with(basic("Mountain"))
        .with(basic("Swamp"))
        .four_of_all();
    built(&deck, &deck)
}

/// The enabled triggers of an ability of a card, once its event happened.
fn waiting(
    net: &Live,
    side: &str,
    card: &str,
    index: i64,
    more: &[(&str, f64)],
) -> (Marking, Vec<Arc<Transition>>) {
    let mut marking =
        put!(initial(net, side, "main1"); "lib:{side}" => 20, "trig:{side}:{card}:{index}" => 1);
    for (place, n) in more {
        marking.set(Sym::from(place.replace("SIDE", side)), *n);
    }
    let waits = sym!("trig:{side}:{card}:{index}");
    let found = net
        .enabled_transitions(&marking)
        .into_iter()
        .filter(|t| t.is("trigger") && t.takes(waits))
        .collect();
    (marking, found)
}

#[test]
fn any_amount_of_life_is_one_way_per_amount() {
    let net = net();
    for (side, _) in SEATS {
        let (marking, found) = waiting(&net, side, NECRO, 1, &[]);
        let numbers = net.transitions.numbers.as_ref().expect("read");
        // whatever the life there is, all of it may be paid, and no more
        for life in [7, 20, 47] {
            let there = marking.with(sym!("startLife:{side}"), f64::from(life));
            let larger = found
                .iter()
                .flat_map(|t| numbers.larger(t).take_while(|t| net.enabled(&there, t)));
            let most = found
                .iter()
                .filter(|t| net.enabled(&there, t))
                .cloned()
                .chain(larger)
                .filter_map(|t| t.told("chosen").num())
                .fold(0.0, f64::max);
            assert_eq!(most, f64::from(life));
        }
        for n in [1, 5, 19] {
            let t = found
                .iter()
                .cloned()
                .chain(found.iter().flat_map(|t| numbers.larger(t).take(10)))
                .find(|t| *t.told("chosen") == Ir::Int(n))
                .unwrap_or_else(|| panic!("{n} life may be paid"));
            let after = net.fire(&marking, &t);
            assert_eq!(
                (
                    after.at(sym!("lifeLost:{side}")),
                    after.at(sym!("drawReq:{side}"))
                ),
                (n as f64, n as f64)
            );
        }
        assert!(found.iter().any(|t| t.told("declined").truthy()));
    }
}

#[test]
fn up_to_two_cards_are_discarded_and_as_many_drawn() {
    let net = net();
    for (side, _) in SEATS {
        let hand = [
            ("hand:SIDE", 3.0),
            ("hand:SIDE:Mountain", 2.0),
            ("hand:SIDE:Swamp", 1.0),
        ];
        let (marking, found) = waiting(&net, side, FABLE, 1, &hand);
        let mut pairs: Vec<Vec<&str>> = vec![];
        for t in &found {
            let both: Vec<&str> = t
                .told("discardsBoth")
                .items()
                .iter()
                .map(Ir::text)
                .collect();
            let after = net.fire(&marking, t);
            let (left, drawn) = (
                after.at(sym!("hand:{side}")),
                after.at(sym!("drawReq:{side}")),
            );
            assert_eq!(left + drawn, 3.0, "{}", t.id);
            if !both.is_empty() {
                assert_eq!(drawn, 2.0);
                assert_eq!(after.at(sym!("gy:{side}")), 2.0);
                pairs.push(both);
            }
        }
        pairs.sort();
        assert_eq!(pairs, [["Mountain", "Mountain"], ["Mountain", "Swamp"]]);
        for card in ["Mountain", "Swamp"] {
            assert!(found.iter().any(|t| *t.told("discards") == *card));
        }
        // with no card in hand nothing is drawn
        let (marking, found) = waiting(&net, side, FABLE, 1, &[]);
        for t in &found {
            assert_eq!(
                net.fire(&marking, t).at(sym!("drawReq:{side}")),
                0.0,
                "{}",
                t.id
            );
        }
    }
}

/// "Up to N" is written for every size: three cards, one of them twice.
#[test]
fn up_to_three_cards_are_every_set_of_three() {
    let fable = cards().get(FABLE).clone();
    let three = Ir::parse(&fable.json(true).replace(
        r#""maximum": {"kind": "integer", "value": 2}"#,
        r#""maximum": {"kind": "integer", "value": 3}"#,
    ))
    .expect("JSON");
    assert!(three != fable, "the maximum is where it was");
    let deck = cards()
        .with(three)
        .with(basic("Mountain"))
        .with(basic("Swamp"))
        .four_of_all();
    let net = built(&deck, &deck);
    let hand = [
        ("hand:SIDE", 3.0),
        ("hand:SIDE:Mountain", 2.0),
        ("hand:SIDE:Swamp", 1.0),
    ];
    let (marking, found) = waiting(&net, "me", FABLE, 1, &hand);
    let of_three: Vec<_> = found
        .iter()
        .filter(|t| t.told("discardsBoth").items().len() == 3)
        .collect();
    assert_eq!(of_three.len(), 1);
    let after = net.fire(&marking, of_three[0]);
    let gone = ["Mountain", "Swamp"].map(|card| after.at(sym!("gy:me:{card}")));
    assert_eq!((gone, after.at(Sym::new("drawReq:me"))), ([2.0, 1.0], 3.0));
}

#[test]
fn a_flip_won_may_turn_it_over() {
    let net = net();
    let ral = cards()
        .names()
        .into_iter()
        .find(|n| n.starts_with("Ral, Monsoon"))
        .expect("the card");
    for (side, _) in SEATS {
        let (place, won) = (format!("bf:{side}:{ral}"), format!("won:{side}:{ral}:1"));
        // (a creature on the battlefield is counted among the permanents and the creatures too)
        let there = [
            (&place[..], 1.0),
            ("perms:SIDE", 1.0),
            ("creatures:SIDE", 1.0),
        ];
        let (_, found) = waiting(&net, side, &ral, 1, &there);
        assert!(!found.iter().any(|t| t.told("turnsOver").truthy()));
        let (marking, found) = waiting(&net, side, &ral, 1, &[&there[..], &[(&won, 1.0)]].concat());
        let turned = found
            .iter()
            .find(|t| t.told("turnsOver").truthy())
            .expect("the other face");
        let after = net.fire(&marking, turned);
        assert_eq!(after.at(Sym::from(place.as_str())), 0.0);
    }
}
