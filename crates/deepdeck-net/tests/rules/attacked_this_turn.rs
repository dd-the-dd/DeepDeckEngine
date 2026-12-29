use super::*;

const NAME: &str = "Broadside Bombardiers";

fn cards() -> Cards {
    Cards::read(include_str!("../fixtures/attacked_this_turn_ir.json")).with(creature("Bear", "2"))
}

fn net() -> Live {
    let deck = cards().four(&[NAME, "Bear"]);
    built(&deck, &deck)
}

fn boasts(net: &Live, marking: &Marking, side: &str) -> bool {
    !moves(net, marking, "activate", side, NAME).is_empty()
}

fn until(net: &Live, mut marking: Marking, phase: Sym) -> Marking {
    for _ in 0..60 {
        if marking.at(phase) > 0.0 {
            return marking;
        }
        let ready = net.enabled_transitions(&marking);
        let next = ready
            .iter()
            .find(|t| t.is("draw"))
            .or_else(|| ready.iter().find(|t| t.is("pass")))
            .expect("a pass");
        marking = go(net, &marking, next);
    }
    panic!("{phase} is not reached")
}

#[test]
fn only_after_it_attacked() {
    let net = net();
    for (side, foe) in SEATS {
        for attacker in [Some(NAME), Some("Bear"), None] {
            let marking = net.settle(
                &put!(initial(&net, side, "main1"); "bf:{side}:{NAME}" => 1, "bf:{side}:Bear" => 1,
                "creatures:{side}" => 2, "perms:{side}" => 2, "once:{side}:{NAME}" => 1),
            );
            assert!(!boasts(&net, &marking, side));
            let mut marking = until(&net, marking, sym!("phase:{side}:declareAttackers"));
            if let Some(attacker) = attacker {
                marking = go_by_id(&net, &marking, sym!("attack:{side}:{attacker}"));
            }
            assert_eq!(boasts(&net, &marking, side), attacker == Some(NAME));
            let second = until(&net, marking, sym!("phase:{side}:main2"));
            assert_eq!(boasts(&net, &second, side), attacker == Some(NAME));
            assert!(!boasts(
                &net,
                &until(&net, second, sym!("phase:{foe}:upkeep")),
                side
            )); // another turn
        }
    }
}

#[test]
fn the_attacks_the_engine_lists() {
    let (cards, net) = (cards(), net());
    let there = |instance: &str, name: &str| {
        ir!({"instanceId": instance, "owner": "p1", "controller": "p1",
        "definition": cards.get(name), "tapped": true})
    };
    for (kind, turn, open) in [
        ("attackerDeclared", 3_i64, true),
        ("attackerDeclared", 2, false),
        ("blockerDeclared", 3, false),
    ] {
        let mine = player("p1").with("battlefield", ir!([there("b", NAME), there("o", "Bear")]));
        let event = ir!({"kind": kind, "turnNumber": turn, "playerId": "p1", "cardInstanceId": "b", "detail": Ir::empty()});
        let marking = seen(
            &net,
            "p1",
            ir!({"players": ir!([mine, player("p2")]), "activePlayerId": "p1", "step": "main2",
            "turnNumber": 3_i64, "events": ir!([event])}),
        );
        assert_eq!(
            marking.at(sym!("attackedThisTurn:me:{NAME}")) > 0.0,
            open,
            "{kind} {turn}"
        );
    }
}

#[test]
fn an_activation_with_a_target_waits_for_its_condition() {
    // threshold: "activate only if there are seven or more cards in your graveyard", for the move held on the stack too
    let deck = cards().four(&["Cabal Pit", "Bear"]);
    let net = built(&deck, &deck);
    for (side, _) in SEATS {
        for (cards, open) in [(6, false), (7, true)] {
            let marking = net.settle(&put!(initial(&net, side, "main1"); "bf:{side}:Cabal Pit" => 1, "lands:{side}" => 1,
                "bf:{side}:Bear" => 1, "creatures:{side}" => 1, "perms:{side}" => 2, "mana:{side}:B" => 1, "mana:{side}" => 1,
                "gy:{side}" => cards, "gy:{side}:Bear" => 3, "gy:{side}:Cabal Pit" => 1));
            let aimed = net
                .enabled_transitions(&marking)
                .iter()
                .any(|t| t.is("activate") && t.of(side) && t.told("target").truthy());
            assert_eq!(aimed, open);
        }
    }
}
