use super::*;

const SPHERE: &str = "Damping Sphere";
const RITUAL: &str = "Dark Ritual";

fn cards() -> Cards {
    Cards::read(include_str!("../fixtures/tax_per_spell_ir.json"))
}

fn net() -> Live {
    let deck = cards().four(&[
        SPHERE,
        RITUAL,
        "Smash to Smithereens",
        "Shatterstorm",
        "Ornithopter",
    ]);
    built(&deck, &deck)
}

fn start(net: &Live, (side, keeper): (&str, &str), spheres: i32, hand: &[(&str, i32)]) -> Marking {
    let mut marking = put!(initial(net, side, "main1"); "bf:{keeper}:{SPHERE}" => spheres, "perms:{keeper}" => spheres,
        "artifacts:{keeper}" => spheres, "mana:{side}" => 30, "mana:{side}:B" => 10, "mana:{side}:R" => 10, "mana:{side}:G" => 10,
        "hand:{side}" => hand.iter().map(|(_, n)| *n).sum::<i32>());
    hand.iter()
        .for_each(|(card, n)| marking.set(sym!("hand:{side}:{card}"), f64::from(*n)));
    net.settle(&marking)
}

/// The position after the cast, and the mana it took.
fn cast(net: &Live, marking: &Marking, side: &str, card: &str, target: &str) -> (Marking, f64) {
    let ways = moves(net, marking, "cast", side, card);
    let t = ways.iter().find(|t| t.id.contains(target)).expect("a cast");
    let pool = sym!("mana:{side}");
    let taken = t
        .inputs
        .iter()
        .filter(|(p, _)| *p == pool)
        .map(|(_, w)| w.value(marking))
        .sum::<f64>()
        + t.generic.map_or(0.0, |(_, w)| w.value(marking));
    (resolved(net, &go(net, marking, t)), taken)
}

#[test]
fn one_more_for_each_spell_already_cast() {
    let net = net();
    for seats in SEATS {
        for spheres in [1, 2] {
            let mut marking = start(&net, seats, spheres, &[(RITUAL, 4)]);
            for already in 0..4 {
                let (after, taken) = cast(&net, &marking, seats.0, RITUAL, "");
                assert_eq!(taken, f64::from(1 + spheres * already));
                marking = after;
            }
        }
    }
}

#[test]
fn the_spells_of_the_other_player_do_not_count() {
    let net = net();
    for (side, foe) in SEATS {
        let marking = put!(start(&net, (side, foe), 1, &[(RITUAL, 2)]); "storm:{foe}" => 3);
        assert_eq!(cast(&net, &marking, side, RITUAL, "").1, 1.0);
    }
}

#[test]
fn it_counts_the_spells_cast_before_it_came() {
    let net = net();
    for seats in SEATS {
        let mut marking = start(&net, seats, 0, &[(RITUAL, 2), (SPHERE, 2)]);
        // two spells cast and one Sphere for the third; three and two for the last
        for (card, asked) in [(RITUAL, 1.0), (SPHERE, 2.0), (SPHERE, 4.0), (RITUAL, 7.0)] {
            let (after, taken) = cast(&net, &marking, seats.0, card, "");
            assert_eq!(taken, asked, "{card}");
            marking = after;
        }
    }
}

#[test]
fn it_ends_as_the_last_one_leaves() {
    let net = net();
    for (side, foe) in SEATS {
        for (name, target) in [("Smash to Smithereens", SPHERE), ("Shatterstorm", "")] {
            let marking = start(&net, (side, foe), 1, &[(RITUAL, 2), (name, 1)]);
            let marking = cast(&net, &marking, side, RITUAL, "").0;
            let marking = cast(&net, &marking, side, name, target).0;
            assert_eq!(
                (
                    marking.at(sym!("bf:{foe}:{SPHERE}")),
                    cast(&net, &marking, side, RITUAL, "").1
                ),
                (0.0, 1.0),
                "{name}"
            );
        }
    }
}

#[test]
fn the_count_starts_again_with_the_turn() {
    let net = net();
    let timing = |p: &Sym| p.starts_with("phase:") || p.starts_with("window:");
    for seats in SEATS {
        let side = seats.0;
        let mut marking = cast(
            &net,
            &start(&net, seats, 1, &[(RITUAL, 2)]),
            side,
            RITUAL,
            "",
        )
        .0;
        assert!(!held(&marking, "perCast:").is_empty());
        marking.0.retain(|p, _| !timing(p));
        initial(&net, side, "cleanup")
            .iter()
            .filter(|(p, _)| timing(p))
            .for_each(|(p, v)| marking.set(p, v));
        assert!(
            held(
                &go_by_id(&net, &marking, sym!("pass:{side}:cleanup")),
                "perCast:"
            )
            .is_empty()
        );
    }
}

#[test]
fn a_position_shows_what_is_asked() {
    let net = net();
    let sphere = ir!({"instanceId": "b:1", "owner": "b", "controller": "b",
        "definition": ir!({"name": SPHERE, "typeLine": cards().get(SPHERE).get("typeLine")})});
    let events = Ir::list(["a:0", "a:1"].map(
        |c| ir!({"kind": "spellCast", "playerId": "a", "turnNumber": 4_i64, "cardInstanceId": c}),
    ));
    let marking = seen(
        &net,
        "a",
        ir!({"turnNumber": 4_i64, "activePlayer": 0_i64, "step": "precombatMain", "stack": nothing(),
        "players": ir!([player("a"), player("b").with("battlefield", ir!([sphere]))]), "events": events}),
    );
    let asked = held(&marking, "perCast:");
    assert!(
        asked.len() == 1 && asked[0].starts_with(&format!("perCast:me:opponent:{SPHERE}")),
        "{asked:?}"
    );
    assert_eq!(marking.at(asked[0]), 2.0);
}

#[test]
fn a_cost_changed_for_some_casts_only_is_reported() {
    let cards = cards();
    for (name, limit) in [
        (
            "Roadside Blowout",
            "reduceOwnGenericCastingCost:targetWhere",
        ),
        ("Alisaie Leveilleur", "reduceCastingCost:castOrdinal"),
    ] {
        let net = built(
            &[cards.get(name).clone(), cards.get("Ornithopter").clone()],
            &[],
        );
        assert_eq!(reported(&net, &format!("cost:{limit}")), 1);
    }
}
