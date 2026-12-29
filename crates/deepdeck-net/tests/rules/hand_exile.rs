use super::*;

const GUIDE: &str = "Simian Spirit Guide";

fn net() -> Live {
    let deck = Cards::read(include_str!("../fixtures/hand_exile_ir.json")).four_of_all();
    built(&deck, &deck)
}

#[test]
fn the_card_that_makes_mana_from_the_hand_is_exiled() {
    let net = net();
    for (side, _) in SEATS {
        let marking = net.settle(
            &put!(initial(&net, side, "main1"); "hand:{side}" => 1, "hand:{side}:{GUIDE}" => 1),
        );
        let after = net.fire(&marking, &moves(&net, &marking, "mana", side, GUIDE)[0]);
        assert_eq!(
            (
                after.at(sym!("exile:{side}")),
                after.at(sym!("gy:{side}")),
                after.at(sym!("hand:{side}"))
            ),
            (1.0, 0.0, 0.0)
        );
        assert_eq!(
            (
                after.at(sym!("mana:{side}")),
                after.at(sym!("mana:{side}:R"))
            ),
            (1.0, 1.0)
        );
    }
}

/// The card exiled for a cast has its own name, its enter triggers stopped (Torpor Orb) or not. It is named for the net's
/// player alone.
#[test]
fn the_exiled_card_is_named_with_its_triggers_stopped_too() {
    let net = net();
    for quiet in [true, false] {
        for (side, exiled) in [
            ("me", &["Fury", "Lightning Bolt", GUIDE][..]),
            ("opponent", &[]),
        ] {
            let mut named: Vec<&str> = net
                .transitions
                .values()
                .filter(|t| {
                    t.is("cast")
                        && t.of(side)
                        && of_card(t, "Fury")
                        && t.id.contains("~quiet") == quiet
                })
                .map(|t| t.told("pitches").text())
                .filter(|name| !name.is_empty())
                .collect();
            named.sort_unstable();
            named.dedup();
            assert_eq!(named, exiled, "{side}, stopped: {quiet}");
        }
    }
}
