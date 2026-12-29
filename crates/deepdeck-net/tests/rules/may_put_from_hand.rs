use super::*;

const URO: &str = "Uro, Titan of Nature's Wrath";
const SPIRAL: &str = "Growth Spiral";

fn cards() -> Cards {
    Cards::read(include_str!("../fixtures/may_put_from_hand_ir.json"))
}

fn net() -> Live {
    let deck = cards().with(basic("Forest")).four_of_all();
    built(&deck, &deck)
}

/// What each cast of the first card of `hand` leaves, by the card it puts from the hand ("": none).
fn ways(net: &Live, side: &str, hand: &[&str]) -> Map<&'static str, Marking> {
    let mut marking = put!(with_mana(initial(net, side, "main1"), side); "hand:{side}" => hand.len() as i32, "lib:{side}" => 20);
    hand.iter()
        .for_each(|card| marking.set(sym!("hand:{side}:{card}"), 1.0));
    let marking = net.settle(&marking);
    moves(net, &marking, "cast", side, hand[0])
        .iter()
        .map(|t| (t.told("picks").text(), go(net, &marking, t)))
        .collect()
}

#[test]
fn it_is_cast_without_a_card_to_put() {
    let net = net();
    for (side, _) in SEATS {
        for card in cards().names() {
            let after = ways(&net, side, &[card.as_str()]);
            assert!(after.len() == 1 && after.contains_key(""), "{card}");
        }
        let drawn = &ways(&net, side, &[SPIRAL])[""];
        assert_eq!(
            (
                drawn.at(sym!("drawReq:{side}")),
                drawn.at(sym!("lands:{side}"))
            ),
            (1.0, 0.0)
        );
        let titan = &ways(&net, side, &[URO])[""];
        assert_eq!(
            (
                titan.at(sym!("lifeGained:{side}")),
                titan.at(sym!("drawReq:{side}"))
            ),
            (3.0, 1.0)
        );
    }
}

#[test]
fn with_a_land_it_is_a_choice() {
    let net = net();
    for (side, _) in SEATS {
        let after = ways(&net, side, &[SPIRAL, "Forest"]);
        assert_eq!(after.len(), 2);
        for (picked, lands, hand) in [("Forest", 1.0, 0.0), ("", 0.0, 1.0)] {
            let m = &after[picked];
            assert_eq!(
                (
                    m.at(sym!("lands:{side}")),
                    m.at(sym!("hand:{side}:Forest")),
                    m.at(sym!("hand:{side}"))
                ),
                (lands, hand, hand)
            );
            assert_eq!(m.at(sym!("drawReq:{side}")), 1.0);
        }
    }
}
