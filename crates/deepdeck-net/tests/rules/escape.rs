use super::*;

const GOYF: &str = "Nethergoyf";
const PHLAGE: &str = "Phlage, Titan of Fire's Fury";
const PUSH: &str = "Fatal Push";
const SEIZE: &str = "Thoughtseize";
const BAUBLE: &str = "Mishra's Bauble";
const VAULT: &str = "Vault of Whispers";
const SWAMP: &str = "Swamp";

fn net() -> Live {
    let deck = Cards::read(include_str!("../fixtures/escape_ir.json"))
        .with(basic(SWAMP))
        .four_of_all();
    built(&deck, &deck)
}

fn position(net: &Live, side: &str, grave: &[&str]) -> Marking {
    let mut marking = with_mana(initial(net, side, "main1"), side);
    for card in grave {
        marking.add(sym!("gy:{side}"), 1.0);
        marking.add(sym!("gy:{side}:{card}"), 1.0);
    }
    net.settle(&marking)
}

fn escapes(net: &Live, marking: &Marking, side: &str, card: &str) -> Vec<Arc<Transition>> {
    net.enabled_transitions(marking)
        .into_iter()
        .filter(|t| t.of(side) && of_card(t, card) && t.id.contains("@escape"))
        .collect()
}

/// `card` escapes, and each card asked is exiled, `first` when it may be.
fn escaped(net: &Live, marking: &Marking, side: &str, card: &str, first: &str) -> Marking {
    let mut marking = go(net, marking, &escapes(net, marking, side, card)[0]);
    while !held(&marking, &format!("delveReq:{side}")).is_empty() {
        let mut ways = net.enabled_transitions(&marking);
        ways.retain(|t| t.is("delve") && t.of(side));
        marking = go(
            net,
            &marking,
            ways.iter().find(|t| of_card(t, first)).unwrap_or(&ways[0]),
        );
    }
    marking
}

#[test]
fn four_card_types_among_the_others() {
    let net = net();
    let cases: [(&[&str], bool); 6] = [
        (&[SWAMP, PUSH, SEIZE, BAUBLE], true),
        (&[SWAMP, PUSH, SEIZE, PHLAGE], true),
        (&[SWAMP, PUSH, SEIZE], false),
        (&[SWAMP, SWAMP, PUSH, PUSH, SEIZE, SEIZE], false),
        (&[PUSH, SEIZE, VAULT], true),
        (&[], false),
    ];
    for (side, _) in SEATS {
        for (others, may) in cases {
            let marking = position(&net, side, &[&[GOYF][..], others].concat());
            assert_eq!(
                !escapes(&net, &marking, side, GOYF).is_empty(),
                may,
                "{others:?}"
            );
        }
        // a second copy is a creature card of its own
        assert!(
            !escapes(
                &net,
                &position(&net, side, &[GOYF, GOYF, SWAMP, PUSH, SEIZE]),
                side,
                GOYF
            )
            .is_empty()
        );
    }
}

#[test]
fn the_cards_leave_the_graveyard() {
    let net = net();
    for (side, _) in SEATS {
        let after = escaped(
            &net,
            &position(&net, side, &[GOYF, SWAMP, PUSH, SEIZE, BAUBLE, BAUBLE]),
            side,
            GOYF,
            "",
        );
        assert_eq!(
            (
                after.at(sym!("creatures:{side}")),
                after.at(sym!("gy:{side}"))
            ),
            (1.0, 1.0)
        );
        assert_eq!(after.at(sym!("gy:{side}:{BAUBLE}")), 1.0);
        assert!(
            [SWAMP, PUSH, SEIZE, GOYF]
                .iter()
                .all(|c| after.at(sym!("gy:{side}:{c}")) == 0.0)
        );
    }
}

#[test]
fn a_card_of_two_types_counts_for_both() {
    let net = net();
    for (side, _) in SEATS {
        let after = escaped(
            &net,
            &position(&net, side, &[GOYF, VAULT, PUSH, SEIZE]),
            side,
            GOYF,
            "",
        );
        assert_eq!(
            (
                after.at(sym!("gy:{side}")),
                after.at(sym!("creatures:{side}"))
            ),
            (0.0, 1.0)
        );
    }
}

#[test]
fn five_others_for_a_titan_and_my_choice_of_them() {
    let net = net();
    for (side, _) in SEATS {
        assert!(
            escapes(
                &net,
                &position(&net, side, &[PHLAGE, SWAMP, SWAMP, SWAMP, SWAMP]),
                side,
                PHLAGE
            )
            .is_empty()
        );
        let marking = position(
            &net,
            side,
            &[PHLAGE, SWAMP, SWAMP, SWAMP, SWAMP, PUSH, GOYF],
        );
        let after = escaped(
            &net,
            &marking,
            side,
            PHLAGE,
            if side == "me" { SWAMP } else { "" },
        );
        assert_eq!(
            (
                after.at(sym!("gy:{side}")),
                after.at(sym!("creatures:{side}"))
            ),
            (1.0, 1.0)
        );
    }
}

#[test]
fn a_kept_card_can_be_kept() {
    let net = net();
    let marking = position(
        &net,
        "me",
        &[PHLAGE, SWAMP, SWAMP, SWAMP, SWAMP, SWAMP, GOYF],
    );
    let after = escaped(&net, &marking, "me", PHLAGE, SWAMP);
    assert_eq!(
        (after.of("gy:me"), after.of("gy:me:Nethergoyf")),
        (1.0, 1.0)
    );
}

#[test]
fn no_escape_twice_with_the_same_cards() {
    let net = net();
    for (side, _) in SEATS {
        let marking = position(
            &net,
            side,
            &[PHLAGE, PHLAGE, SWAMP, SWAMP, SWAMP, SWAMP, SWAMP],
        );
        assert!(
            escapes(
                &net,
                &escaped(&net, &marking, side, PHLAGE, SWAMP),
                side,
                PHLAGE
            )
            .is_empty()
        );
    }
}

#[test]
fn nothing_is_left_unread() {
    assert!(!net().unclassified.keys().any(|k| k.starts_with("escape:")));
}
