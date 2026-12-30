use super::*;

fn net(name: &str, side: &str) -> Live {
    let cards = Cards::read(include_str!("../fixtures/enter_target_ir.json")).with(basic("Swamp"));
    let (mine, theirs) = (
        cards.four(&[name, "Swamp"]),
        cards.four(&["Grizzly Bears", "Lotus Petal", "Swamp"]),
    );
    if side == "me" {
        built(&mine, &theirs)
    } else {
        built(&theirs, &mine)
    }
}

fn position(net: &Live, name: &str, side: &str) -> Marking {
    put!(with_mana(initial(net, side, "main1"), side); "hand:{side}" => 1, "hand:{side}:{name}" => 1)
}

/// What the casts of `name` target now: "" for one with no target.
fn aims(net: &Live, name: &str, side: &str, marking: Marking) -> Vec<&'static str> {
    let mut out: Vec<_> = moves(net, &net.settle(&marking), "cast", side, name)
        .iter()
        .map(|t| t.told("target").text())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[test]
fn it_is_cast_with_nothing_to_target_and_must_target_what_is_there() {
    for (side, foe) in SEATS {
        for (name, target, count) in [
            ("Portable Hole", "Lotus Petal", "artifacts"),
            ("Nowhere to Run", "Grizzly Bears", "creatures"),
        ] {
            let net = net(name, side);
            assert_eq!(aims(&net, name, side, position(&net, name, side)), [""]);
            let there = put!(position(&net, name, side); "bf:{foe}:{target}" => 1, "perms:{foe}" => 1, "{count}:{foe}" => 1);
            assert_eq!(aims(&net, name, side, there), [target]);
        }
    }
}

#[test]
fn the_permanent_enters_and_nothing_else_happens() {
    let name = "Portable Hole";
    for (side, foe) in SEATS {
        let net = net(name, side);
        let marking = net.settle(
            &put!(initial(&net, side, "main1"); "hand:{side}" => 1, "hand:{side}:{name}" => 1,
            "mana:{side}" => 1, "mana:{side}:W" => 1),
        );
        let after = go(
            &net,
            &marking,
            &moves(&net, &marking, "cast", side, name)[0],
        );
        assert_eq!(after.at(sym!("bf:{side}:{name}")), 1.0);
        assert_eq!(
            after.at(sym!("perms:{side}")),
            marking.at(sym!("perms:{side}")) + 1.0
        );
        assert!(held(&after, "exile:").is_empty() && held(&after, &format!("gy:{foe}")).is_empty());
    }
}

#[test]
fn another_permanent_of_its_controller_s_is_a_target_too() {
    let name = "Flickerwisp";
    for (side, _) in SEATS {
        let net = net(name, side);
        let bare = || position(&net, name, side);
        assert_eq!(aims(&net, name, side, bare()), [""]);
        let land = put!(bare(); "bf:{side}:Swamp" => 1, "lands:{side}" => 1, "perms:{side}" => 1);
        assert!(!aims(&net, name, side, land).contains(&""));
        let second =
            put!(bare(); "bf:{side}:{name}" => 1, "creatures:{side}" => 1, "perms:{side}" => 1);
        assert!(!aims(&net, name, side, second).contains(&""));
    }
}

#[test]
fn a_permanent_already_tapped_may_be_the_one_tapped() {
    let name = "Floodpits Drowner";
    for (side, foe) in SEATS {
        let there = |net: &Live, name: &str, zone: &str| put!(position(net, name, side); "{zone}:{foe}:Grizzly Bears" => 1, "creatures:{foe}" => 1, "perms:{foe}" => 1);
        let drowner = net(name, side);
        assert!(aims(&drowner, name, side, position(&drowner, name, side)).contains(&""));
        assert!(aims(&drowner, name, side, there(&drowner, name, "tapped")).contains(&""));
        assert_eq!(
            aims(&drowner, name, side, there(&drowner, name, "bf")),
            ["Grizzly Bears"]
        );
        let board = net("Skateboard", side);
        assert!(
            aims(
                &board,
                "Skateboard",
                side,
                there(&board, "Skateboard", "bf")
            )
            .contains(&"")
        ); // it may tap itself
    }
}

#[test]
fn a_permanent_that_is_its_own_target_is_reported() {
    assert!(reported(&net("Extinguisher Battleship", "me"), "target:itself") > 0);
    assert_eq!(reported(&net("Portable Hole", "me"), "target:itself"), 0);
}

/// "You don't control": the opponent's permanents only, and never the one that enters.
#[test]
fn what_its_controller_controls_is_no_target() {
    let name = "Skyclave Apparition";
    let cards = Cards::read(include_str!("../fixtures/enter_target_ir.json"));
    let deck = cards.four(&[name, "Grizzly Bears", "Lotus Petal"]);
    let net = built(&deck, &deck);
    for (side, foe) in SEATS {
        let taken = |whose: &str| {
            let zones = ["bf", "tapped", "new"].map(|zone| format!("{zone}:{whose}:"));
            net.transitions
                .values()
                .filter(|t| t.of(side) && of_card(t, name) && !t.told("target").is_null())
                .flat_map(|t| t.inputs.clone())
                .filter(|(p, _)| zones.iter().any(|zone| p.starts_with(zone.as_str())))
                .map(|(p, _)| p.rsplit(':').next().expect("a name").to_string())
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert!(taken(side).is_empty(), "{side}: {:?}", taken(side));
        for theirs in ["Grizzly Bears", "Lotus Petal", name] {
            assert!(
                taken(foe).contains(theirs),
                "{side}: {theirs} of the opponent's"
            );
        }
        // both have a creature there: one of them may be aimed at, or none ("up to one")
        let board = put!(position(&net, name, side);
            "bf:{side}:Grizzly Bears" => 1, "creatures:{side}" => 1, "perms:{side}" => 1);
        assert_eq!(aims(&net, name, side, board.clone()), [""]);
        let board =
            put!(board; "bf:{foe}:Grizzly Bears" => 1, "creatures:{foe}" => 1, "perms:{foe}" => 1);
        assert_eq!(aims(&net, name, side, board), ["", "Grizzly Bears"]);
    }
}
