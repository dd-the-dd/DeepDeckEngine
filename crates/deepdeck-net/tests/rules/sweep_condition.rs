use super::*;

/// Both players' net and `side` with `card` in hand and mana, a creature and an enchantment on each side.
fn net(card: &str) -> Live {
    let rune =
        ir!({"name": "Rune", "typeLine": "Enchantment", "manaCost": "{G}", "rules": nothing()});
    let cards = Cards::read(include_str!("../fixtures/sweep_condition_ir.json"))
        .with(creature("Bear", "4"))
        .with(rune)
        .with(basic("Plains"));
    let deck = cards.four(&[card, "Bear", "Rune", "Plains"]);
    built(&deck, &deck)
}

fn position(net: &Live, side: &str, card: &str) -> Marking {
    let mut marking = put!(with_mana(initial(net, side, "main1"), side); "hand:{side}" => 1, "hand:{side}:{card}" => 1,
        "mana:{side}" => 25, "mana:{side}:W" => 5, "mana:{side}:U" => 5, "mana:{side}:B" => 5, "mana:{side}:R" => 5, "mana:{side}:G" => 5);
    for (q, _) in SEATS {
        marking = put!(marking; "bf:{q}:Bear" => 1, "bf:{q}:Rune" => 1, "creatures:{q}" => 1, "perms:{q}" => 2);
        if net.has(sym!("enchantments:{q}")) {
            marking.set(sym!("enchantments:{q}"), 1.0);
        }
    }
    marking
}

#[test]
fn all_creatures_only_once_life_was_gained_this_turn() {
    let name = "Withering Curse";
    let net = net(name);
    for (side, _) in SEATS {
        for (gained, before, left) in [(0, 0, 1.0), (5, 5, 1.0), (1, 0, 0.0), (7, 5, 0.0)] {
            let marking = net.settle(&put!(position(&net, side, name); "lifeGained:{side}" => gained, "gainedAtTurn:{side}" => before));
            let casts = moves(&net, &marking, "cast", side, name);
            assert_eq!(casts.len(), 1); // which of the two is no choice
            let after = resolved(&net, &go(&net, &marking, &casts[0]));
            for (q, _) in SEATS {
                assert_eq!(
                    (
                        after.at(sym!("creatures:{q}")),
                        after.at(sym!("bf:{q}:Bear"))
                    ),
                    (left, left)
                );
                assert_eq!(after.at(sym!("gy:{q}:Bear")), 1.0 - left);
                assert!(left == 0.0 || after.at(sym!("toughEot:{q}:Bear")) == -2.0); // else, -2/-2: a 4/4 stays
            }
        }
    }
}

#[test]
fn a_condition_on_x_is_known_as_the_spell_is_cast() {
    let name = "Martial Coup";
    let net = net(name);
    for (side, foe) in SEATS {
        let marking = net.settle(&position(&net, side, name));
        let (mut small, mut large) = (0, 0);
        for t in moves(&net, &marking, "cast", side, name) {
            let sweeps = t.told("x").num().unwrap_or(0.0) >= 5.0;
            let after = resolved(&net, &go(&net, &marking, &t));
            assert_eq!(
                after.at(sym!("creatures:{foe}")),
                if sweeps { 0.0 } else { 1.0 },
                "{}",
                t.id
            );
            if sweeps { large += 1 } else { small += 1 }
        }
        assert!(small > 0 && large > 0);
    }
}

#[test]
fn a_condition_the_net_does_not_read_is_said_and_destroys_nothing() {
    let net = net("Boompile"); // a coin flip
    assert!(reported(&net, "destroyEach:condition:compare") > 0);
    let bear = |p: &Sym| p.starts_with("bf:") && p.ends_with(":Bear");
    let flips = net
        .transitions
        .values()
        .filter(|t| of_card(t, "Boompile") && t.is("activate"));
    assert!(!flips.flat_map(|t| &t.transfers).any(|(p, _)| bear(p)));
}
