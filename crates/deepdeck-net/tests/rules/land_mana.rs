use super::*;

fn net() -> Live {
    let cards = Cards::read(include_str!("../fixtures/land_mana_ir.json")).with(basic("Swamp"));
    let names = cards.names();
    let deck = cards.four(
        &names
            .iter()
            .map(|n| n.as_str())
            .filter(|n| *n != "Harvest Mage")
            .collect::<Vec<_>>(),
    );
    built(&deck, &deck)
}

/// What one tap of `source` adds, each way, with `there` of the other player in play: "CC" for two colourless.
fn made(
    net: &Live,
    seats: (&str, &str),
    source: &str,
    there: Option<&str>,
    copies: i32,
) -> Vec<String> {
    let (side, foe) = seats;
    let mut marking = put!(initial(net, side, "main1"); "bf:{side}:{source}" => copies, "lands:{side}" => copies, "perms:{side}" => copies);
    if let Some(card) = there {
        marking = put!(marking; "bf:{foe}:{card}" => 1, "perms:{foe}" => 1);
    }
    let marking = net.settle(&marking);
    let mut out: Vec<String> = moves(net, &marking, "mana", side, source)
        .iter()
        .map(|t| {
            let after = net.fire(&marking, t);
            let mut mana: Vec<(Sym, usize)> = held(&after, &format!("mana:{side}:"))
                .into_iter()
                .map(|p| (p, after.at(p) as usize))
                .collect();
            mana.sort_unstable();
            assert_eq!(
                mana.iter().map(|(_, n)| *n as f64).sum::<f64>(),
                after.at(sym!("mana:{side}"))
            );
            mana.iter()
                .map(|(p, n)| p[p.len() - 1..].repeat(*n))
                .collect()
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[test]
fn two_or_more_from_a_land_become_one_colourless() {
    let net = net();
    let cases: [(&str, &[&str], &[&str]); 6] = [
        ("Ancient Tomb", &["CC"], &["C"]),
        ("City of Traitors", &["CC"], &["C"]),
        ("Crystal Vein", &["C", "CC"], &["C"]),
        ("Underground Sea", &["B", "U"], &["B", "U"]),
        ("Swamp", &["B"], &["B"]),
        ("Sol Ring", &["CC"], &["CC"]),
    ];
    for seats in SEATS {
        for (source, free, under) in cases {
            assert_eq!(made(&net, seats, source, None, 1), free, "{source}");
            assert_eq!(
                made(&net, seats, source, Some("Damping Sphere"), 1),
                under,
                "{source}"
            );
        }
    }
}

#[test]
fn an_amount_counted_on_the_board() {
    let net = net();
    for seats in SEATS {
        for copies in [1, 2, 3] {
            assert_eq!(
                made(&net, seats, "Cloudpost", None, copies),
                ["C".repeat(copies as usize)]
            );
            assert_eq!(
                made(&net, seats, "Cloudpost", Some("Damping Sphere"), copies),
                ["C"]
            );
        }
    }
}

#[test]
fn the_type_changes_with_or_without_the_amount() {
    let net = net();
    for seats in SEATS {
        for source in ["Ancient Tomb", "Underground Sea", "Swamp"] {
            assert_eq!(
                made(&net, seats, source, Some("Contamination"), 1),
                ["B"],
                "{source}"
            );
        }
        assert_eq!(
            made(&net, seats, "Sol Ring", Some("Contamination"), 1),
            ["CC"]
        );
        assert_eq!(
            made(&net, seats, "Ancient Tomb", Some("Ritual of Subdual"), 1),
            ["CC"]
        );
        assert_eq!(
            made(&net, seats, "Swamp", Some("Ritual of Subdual"), 1),
            ["C"]
        );
    }
}

#[test]
fn the_life_the_land_costs_is_still_lost() {
    let net = net();
    for (side, _) in SEATS {
        let ways: Vec<_> = net
            .transitions
            .values()
            .filter(|t| t.is("mana") && t.of(side) && of_card(t, "Ancient Tomb"))
            .collect();
        assert!(ways.len() > 1 && ways.iter().all(|t| gives(t, sym!("lifeLost:{side}"))));
    }
    assert!(!net.unread.contains_key(&Sym::new("Damping Sphere")));
    assert_eq!(reported(&net, "modifier:replaceLandManaType"), 0);
}
