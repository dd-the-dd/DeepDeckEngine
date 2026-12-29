use super::*;

fn net() -> Live {
    let spark =
        ir!({"name": "Spark", "typeLine": "Instant", "manaCost": "{R}", "rules": nothing()});
    let deck = Cards::read(include_str!("../fixtures/counters_then_counted_ir.json"))
        .with(spark)
        .four_of_all();
    built(&deck, &deck)
}

fn position(net: &Live, side: &str, card: &str, counter: &str, held: i32) -> Marking {
    put!(initial(net, side, "main1"); "bf:{side}:{card}" => 1, "perms:{side}" => 1, "pctr:{side}:{card}:{counter}" => held,
         "mana:{side}" => 6, "mana:{side}:R" => 3, "mana:{side}:U" => 3)
}

#[test]
fn the_counter_just_put_is_counted() {
    let net = net();
    for (side, _) in SEATS {
        for (card, counter) in [("The One Ring", "burden"), ("Insight Engine", "charge")] {
            for held in [0, 3] {
                let marking = net.settle(&position(&net, side, card, counter, held));
                let after = net.fire(&marking, &moves(&net, &marking, "activate", side, card)[0]);
                let more = f64::from(held) + 1.0;
                assert_eq!(
                    (
                        after.at(sym!("pctr:{side}:{card}:{counter}")),
                        after.at(sym!("drawReq:{side}"))
                    ),
                    (more, more)
                );
            }
        }
    }
}

#[test]
fn the_damage_of_a_trigger_that_puts_one_first() {
    let net = net();
    for (side, foe) in SEATS {
        for held in [0, 2] {
            let marking = net.settle(
                &put!(position(&net, side, "Aria of Flame", "verse", held); "hand:{side}" => 1,
                "hand:{side}:Spark" => 1),
            );
            let after = go(
                &net,
                &marking,
                &moves(&net, &marking, "cast", side, "Spark")[0],
            );
            let lost = sym!("lifeLost:{foe}");
            let hits = net
                .enabled_transitions(&after)
                .iter()
                .filter(|t| of_card(t, "Aria of Flame"))
                .map(|t| go(&net, &after, t).at(lost))
                .reduce(f64::max)
                .unwrap_or(after.at(lost));
            assert_eq!(hits, f64::from(held) + 1.0);
        }
    }
}

/// The Ring's upkeep: one life for each counter, and no new counter.
#[test]
fn a_loss_that_puts_none_counts_those_there() {
    let net = net();
    for (side, _) in SEATS {
        let lost = sym!("lifeLost:{side}");
        let ring = net.transitions.values().find(|t| {
            of_card(t, "The One Ring") && t.of(side) && t.is("trigger") && gives(t, lost)
        });
        let weight = ring
            .expect("its upkeep")
            .outputs
            .iter()
            .rfind(|(p, _)| *p == lost)
            .expect("a loss")
            .1;
        assert_eq!(
            weight.value(&put!(Marking::new(); "pctr:{side}:The One Ring:burden" => 3)),
            3.0
        );
    }
}
