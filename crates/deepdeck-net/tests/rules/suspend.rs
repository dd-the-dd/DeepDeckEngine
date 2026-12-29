use super::*;
use deepdeck_net::Set;

const BOLT: &str = "Rift Bolt";
const BLOOM: &str = "Lotus Bloom";

fn net() -> Live {
    let deck = Cards::read(include_str!("../fixtures/suspend_ir.json"))
        .with(basic("Mountain"))
        .four_of_all();
    built(&deck, &deck)
}

fn start(net: &Live, side: &str, card: &str, step: &str) -> Marking {
    put!(initial(net, side, step); "hand:{side}" => 1, "hand:{side}:{card}" => 1, "mana:{side}" => 9, "mana:{side}:R" => 9,
         "mana:{side}:B" => 9, "mana:{side}:G" => 9)
}

/// `side`'s next upkeep.
fn upkeep(net: &Live, side: &str, marking: &Marking) -> Marking {
    let timing = |p: &Sym| p.starts_with("phase:") || p.starts_with("window:");
    let mut ready = marking.clone();
    marking
        .iter()
        .filter(|(p, _)| timing(p))
        .for_each(|(p, _)| ready.set(p, 0.0));
    net.settle(&initial(net, side, "untap"))
        .iter()
        .filter(|(p, _)| timing(p))
        .for_each(|(p, v)| ready.set(p, v));
    go_by_id(net, &ready, sym!("pass:{side}:untap"))
}

fn enabled(net: &Live, marking: &Marking) -> Set<Sym> {
    net.enabled_transitions(marking)
        .iter()
        .map(|t| t.id)
        .collect()
}

#[test]
fn it_is_exiled_with_its_time_counters() {
    let net = net();
    for (side, _) in SEATS {
        for (card, counters, paid) in [(BOLT, 1, 1.0), ("Profane Tutor", 2, 2.0), (BLOOM, 3, 0.0)] {
            let before = net.settle(&start(&net, side, card, "main1"));
            let after = go_by_id(&net, &before, sym!("suspend:{side}:{card}"));
            let (exile, mana) = (sym!("exile:{side}"), sym!("mana:{side}"));
            assert_eq!(after.at(sym!("suspended:{side}:{card}:{counters}")), 1.0);
            assert_eq!(
                (
                    after.at(exile) - before.at(exile),
                    before.at(mana) - after.at(mana)
                ),
                (1.0, paid)
            );
            assert_eq!(
                (
                    after.at(sym!("hand:{side}:{card}")),
                    after.at(sym!("storm:{side}"))
                ),
                (0.0, 0.0)
            ); // no spell is cast
        }
    }
}

#[test]
fn a_card_with_no_mana_cost_has_no_other_way() {
    let net = net();
    for (side, _) in SEATS {
        let marking = net.settle(&start(&net, side, BLOOM, "main1"));
        let ways: Vec<Sym> = net
            .enabled_transitions(&marking)
            .iter()
            .filter(|t| of_card(t, BLOOM))
            .map(|t| t.id)
            .collect();
        assert_eq!(ways, [sym!("suspend:{side}:{BLOOM}")]);
    }
    assert_eq!(reported(&net, "keyword:suspend"), 0);
}

#[test]
fn the_last_counter_casts_it_for_free() {
    let net = net();
    for (side, _) in SEATS {
        let mut marking = go_by_id(
            &net,
            &net.settle(&start(&net, side, BLOOM, "main1")),
            sym!("suspend:{side}:{BLOOM}"),
        );
        for left in [2, 1] {
            marking = upkeep(&net, side, &marking);
            assert_eq!(marking.at(sym!("suspended:{side}:{BLOOM}:{left}")), 1.0);
        }
        marking = upkeep(&net, side, &marking);
        let (pass, exile) = (sym!("pass:{side}:upkeep"), sym!("exile:{side}"));
        assert!(!enabled(&net, &marking).contains(&pass)); // it is cast or left before anything else
        let cast = go_by_id(&net, &marking, sym!("cast:{side}:{BLOOM}@given"));
        assert_eq!(
            (
                cast.at(sym!("bf:{side}:{BLOOM}")),
                cast.at(sym!("storm:{side}")),
                cast.at(exile)
            ),
            (1.0, 1.0, 0.0)
        );
        let left = go_by_id(&net, &marking, sym!("leave:given:{side}:{BLOOM}"));
        assert!(left.at(exile) == 1.0 && enabled(&net, &left).contains(&pass));
    }
}

#[test]
fn the_other_player_s_upkeep_takes_no_counter() {
    let net = net();
    for (side, foe) in SEATS {
        let marking = go_by_id(
            &net,
            &net.settle(&start(&net, side, BOLT, "main1")),
            sym!("suspend:{side}:{BOLT}"),
        );
        assert_eq!(
            upkeep(&net, foe, &marking).at(sym!("suspended:{side}:{BOLT}:1")),
            1.0
        );
    }
}

#[test]
fn two_copies_are_cast_one_after_the_other() {
    let net = net();
    for (side, foe) in SEATS {
        let there = put!(start(&net, side, BOLT, "main1"); "suspended:{side}:{BOLT}:1" => 2, "exile:{side}" => 2);
        let mut marking = upkeep(&net, side, &net.settle(&there));
        let (hit, front) = (sym!("lifeLost:{foe}"), format!("cast:{side}:{BOLT}@given"));
        let before = marking.at(hit);
        for _ in 0..2 {
            let ready = net.enabled_transitions(&marking);
            marking = go(
                &net,
                &marking,
                ready
                    .iter()
                    .find(|t| t.id.starts_with(&front) && gives(t, hit))
                    .expect("a free cast"),
            );
        }
        assert_eq!(
            (marking.at(hit) - before, marking.at(sym!("exile:{side}"))),
            (6.0, 0.0)
        );
    }
}

#[test]
fn a_creature_comes_with_haste() {
    let (net, name) = (net(), "Durkwood Baloth");
    for (side, _) in SEATS {
        let there = put!(start(&net, side, BOLT, "main1"); "suspended:{side}:{name}:1" => 1, "exile:{side}" => 1);
        let marking = upkeep(&net, side, &net.settle(&there));
        let cast = go_by_id(&net, &marking, sym!("cast:{side}:{name}@givenReady"));
        assert_eq!(
            (
                cast.at(sym!("bf:{side}:{name}")),
                cast.at(sym!("new:{side}:{name}"))
            ),
            (1.0, 0.0)
        );
    }
}

#[test]
fn only_when_the_card_could_be_cast() {
    let net = net();
    for (side, foe) in SEATS {
        let suspend = sym!("suspend:{side}:{BOLT}");
        assert!(enabled(&net, &net.settle(&start(&net, side, BOLT, "main1"))).contains(&suspend));
        assert!(!enabled(&net, &net.settle(&start(&net, side, BOLT, "upkeep"))).contains(&suspend));
        let law = net.settle(&put!(start(&net, side, BOLT, "main1"); "bf:{side}:Rule of Law" => 1, "perms:{side}" => 1,
            "hand:{side}" => 2, "hand:{side}:Lightning Bolt" => 1));
        assert!(enabled(&net, &law).contains(&suspend));
        let spent = go(
            &net,
            &law,
            &moves(&net, &law, "cast", side, "Lightning Bolt")[0],
        );
        assert!(!enabled(&net, &spent).contains(&suspend));
        // cast from exile: Drannith Magistrate stops it, and the card stays there
        let there = net.settle(&put!(start(&net, side, BLOOM, "main1"); "suspended:{side}:{BLOOM}:1" => 1, "exile:{side}" => 1,
            "bf:{foe}:Drannith Magistrate" => 1));
        let mut ways = enabled(&net, &upkeep(&net, side, &there));
        ways.retain(|t| t.contains(&format!(":{BLOOM}")) && !t.contains("suspend:"));
        assert_eq!(
            ways.into_iter().collect::<Vec<_>>(),
            [sym!("leave:given:{side}:{BLOOM}")]
        );
    }
}

#[test]
fn a_position_shows_the_counters_left() {
    let net = net();
    for (side, _) in SEATS {
        let there = |id: &str, counters: Ir, flags: Ir| ir!({"instanceId": id, "definition": ir!({"name": BLOOM}), "counters": counters, "flags": flags});
        let exile = ir!([
            there("c:1", ir!({"time": 2_i64}), ir!({"suspended": true})),
            there("c:2", Ir::empty(), Ir::empty())
        ]);
        let players = [("p1", "me"), ("p2", "opponent")].map(|(id, seat)| {
            if seat == side {
                player(id).with("exile", exile.clone())
            } else {
                player(id)
            }
        });
        let marking = seen(
            &net,
            "p1",
            ir!({"players": Ir::list(players), "activePlayerId": "p1", "step": "precombatMain",
            "turnNumber": 3_i64}),
        );
        assert_eq!(
            (
                marking.at(sym!("suspended:{side}:{BLOOM}:2")),
                marking.at(sym!("exile:{side}"))
            ),
            (1.0, 2.0)
        );
    }
}
