use super::*;

const ARMY: &str = "Orc Army Token";

fn cards() -> Cards {
    Cards::read(include_str!("../fixtures/token_names_ir.json")).with(basic("Forest"))
}

fn net() -> Live {
    let deck = cards().four(&[
        "Orcish Bowmasters",
        "Cabal Therapy",
        "Malevolent Rumble",
        "Badgermole Cub",
    ]);
    built(&deck, &deck)
}

/// The position the Engine shows with one token of `side`'s and these cards in its graveyard.
fn shown(
    net: &Live,
    side: &str,
    name: &str,
    type_line: &str,
    counters: i64,
    grave: &[&str],
) -> Marking {
    let cards = cards();
    let on_it = if counters > 0 {
        ir!({"+1/+1": counters})
    } else {
        Ir::empty()
    };
    let token = ir!({"instanceId": "t:1", "owner": side, "controller": side, "counters": on_it, "definition": ir!({
        "name": name, "typeLine": type_line, "isToken": true, "power": "0", "toughness": "0"})});
    let grave = Ir::list(grave.iter().enumerate().map(|(n, card)| {
        let card = cards.get(card);
        ir!({"instanceId": format!("g:{n}"), "owner": side, "definition": ir!({
            "name": card.get("name"), "typeLine": card.get("typeLine"), "manaCost": card.get("manaCost")})})
    }));
    let players = ["me", "opponent"].map(|q| {
        if q == side {
            player(q)
                .with("battlefield", ir!([token.clone()]))
                .with("graveyard", grave.clone())
        } else {
            player(q)
        }
    });
    net.settle(&seen(
        net,
        "me",
        ir!({"turnNumber": 4_i64, "activePlayer": i64::from(side != "me"), "step": "precombatMain",
        "stack": nothing(), "players": Ir::list(players), "events": nothing()}),
    ))
}

fn army(net: &Live, side: &str, counters: i64, grave: &[&str]) -> Marking {
    shown(net, side, ARMY, "Creature - Orc Army", counters, grave)
}

fn toughness(net: &Live, marking: &Marking, side: &str, kind: &str) -> f64 {
    net.kinds[&(side.into(), kind.into())].toughness + marking.at(sym!("tough:{side}:{kind}"))
}

#[test]
fn the_net_makes_the_army_a_position_shows() {
    let net = net();
    for (side, _) in SEATS {
        assert_eq!(army(&net, side, 0, &[]).at(sym!("creatures:{side}")), 0.0); // without counters it dies
        for times in [1, 2, 3] {
            let marking =
                net.settle(&put!(initial(&net, side, "main1"); "amassReq:{side}:{ARMY}" => times));
            let there = army(&net, side, i64::from(times), &[]);
            for place in ["boost", "tough", "ctr"] {
                assert_eq!(
                    marking.at(sym!("{place}:{side}:{ARMY}")),
                    there.at(sym!("{place}:{side}:{ARMY}")),
                    "{place}"
                );
            }
            assert_eq!(
                (
                    toughness(&net, &marking, side, ARMY),
                    marking.at(sym!("creatures:{side}"))
                ),
                (f64::from(times), 1.0)
            );
        }
    }
}

#[test]
fn the_army_is_the_kind_the_net_makes() {
    let net = net();
    for (side, _) in SEATS {
        for counters in [1, 2, 5] {
            let marking = army(&net, side, i64::from(counters), &[]);
            let there = [
                held(&marking, &format!("bf:{side}:")),
                held(&marking, &format!("new:{side}:")),
            ]
            .concat();
            assert!(
                there.len() == 1 && there[0].contains(ARMY) && !there[0].contains("unlisted"),
                "{there:?}"
            );
            assert_eq!(
                (
                    toughness(&net, &marking, side, ARMY),
                    marking.at(sym!("creatures:{side}"))
                ),
                (f64::from(counters), 1.0)
            );
        }
    }
}

#[test]
fn a_token_named_without_the_word_is_still_read() {
    let net = net();
    for (side, _) in SEATS {
        let marking = shown(
            &net,
            side,
            "Eldrazi Spawn Token",
            "Creature - Eldrazi Spawn",
            0,
            &[],
        );
        assert!(
            ["bf", "new"]
                .iter()
                .any(|zone| marking.at(sym!("{zone}:{side}:Eldrazi Spawn")) > 0.0)
        );
    }
}

#[test]
fn the_army_pays_for_a_flashback() {
    let net = net();
    for (side, _) in SEATS {
        let marking = army(&net, side, 1, &["Cabal Therapy"]);
        let ready = net.enabled_transitions(&marking);
        let cast = ready
            .iter()
            .find(|t| t.is("cast") && t.of(side) && t.id.contains("@flashback"))
            .expect("a flashback");
        let after = net.fire(&marking, cast);
        assert_eq!(after.at(sym!("creatures:{side}")), 0.0);
        let left: Vec<Sym> = held(&after, "")
            .into_iter()
            .filter(|p| {
                p.contains("Orc Army")
                    && !["boost", "tough", "ctr"].iter().any(|s| p.starts_with(s))
            })
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }
}

#[test]
fn a_bent_land_is_as_tough_as_its_counters() {
    let deck = cards().four(&["Badgermole Cub", "Forest"]);
    let net = built(&deck, &deck);
    let kind = "Forest+earth";
    for (side, _) in SEATS {
        for sizes in [vec![1], vec![2], vec![2, 3]] {
            let mut marking = put!(initial(&net, side, "main1"); "bf:{side}:Forest" => 1, "lands:{side}" => 1, "perms:{side}" => 1);
            for size in &sizes {
                marking =
                    net.settle(&put!(marking; "earthReq:{side}" => 1, "earthSize:{side}" => *size));
                let ready = net.enabled_transitions(&marking);
                let bend = ready
                    .iter()
                    .find(|t| t.id.starts_with(&format!("earthbend:{side}:")) && t.of(side));
                marking = bend.map_or_else(|| net.settle(&marking), |t| go(&net, &marking, t));
            }
            let size = f64::from(sizes.iter().sum::<i32>());
            assert_eq!(
                (
                    marking.at(sym!("bf:{side}:{kind}")),
                    marking.at(sym!("boost:{side}:{kind}"))
                ),
                (1.0, size)
            );
            assert_eq!(toughness(&net, &marking, side, kind), size);
        }
    }
}
