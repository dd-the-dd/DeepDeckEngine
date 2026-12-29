use super::*;

const EMRY: &str = "Emry, Lurker of the Loch";
const JACE: &str = "Jace, Telepath Unbound";

fn net() -> Live {
    let deck = Cards::read(include_str!("../fixtures/graveyard_permission_ir.json"))
        .with(basic("Island"))
        .four_of_all();
    built(&deck, &deck)
}

fn position(net: &Live, side: &str, graveyard: &[&str], step: &str) -> Marking {
    let mut marking = put!(initial(net, side, step); "mana:{side}" => 9, "mana:{side}:R" => 9, "bf:{side}:{EMRY}" => 1,
        "creatures:{side}" => 1, "perms:{side}" => 1);
    for card in graveyard {
        marking.add(sym!("gy:{side}"), 1.0);
        marking.add(sym!("gy:{side}:{card}"), 1.0);
    }
    marking
}

fn enabled(net: &Live, marking: &Marking, kind: &str, with: &str) -> Vec<Sym> {
    let mut out: Vec<Sym> = net
        .enabled_transitions(marking)
        .iter()
        .filter(|t| t.is(kind) && t.id.contains(with))
        .map(|t| t.id)
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn an_artifact_named_is_cast_at_its_cost() {
    let net = net();
    for (side, _) in SEATS {
        let marking = net.settle(&position(
            &net,
            side,
            &["Mox Ruby", "Sol Ring", "Lava Spike"],
            "main1",
        ));
        let ring = sym!("act:{side}:{EMRY}:2>Sol Ring");
        assert_eq!(
            enabled(&net, &marking, "activate", EMRY),
            [sym!("act:{side}:{EMRY}:2>Mox Ruby"), ring]
        );
        assert!(enabled(&net, &marking, "cast", "@permitted").is_empty());
        let after = go_by_id(&net, &marking, ring);
        let permitted = sym!("cast:{side}:Sol Ring@permitted");
        assert_eq!(enabled(&net, &after, "cast", "@permitted"), [permitted]);
        let cast = go_by_id(&net, &after, permitted);
        assert_eq!(
            (
                cast.at(sym!("bf:{side}:Sol Ring")),
                cast.at(sym!("gy:{side}"))
            ),
            (1.0, 2.0)
        );
        assert_eq!(
            (cast.at(sym!("mana:{side}")), cast.at(sym!("storm:{side}"))),
            (8.0, 1.0)
        );
        assert!(enabled(&net, &cast, "cast", "@permitted").is_empty());
        // no artifact, no activation
        let marking = net.settle(&position(&net, side, &["Lava Spike"], "main1"));
        assert!(enabled(&net, &marking, "activate", EMRY).is_empty());
    }
}

#[test]
fn at_the_timing_of_the_card_and_for_the_turn() {
    let net = net();
    for (side, _) in SEATS {
        let marking = net.settle(&position(&net, side, &["Sol Ring"], "upkeep"));
        let named = go_by_id(&net, &marking, sym!("act:{side}:{EMRY}:2>Sol Ring"));
        assert!(enabled(&net, &named, "cast", "@permitted").is_empty());
        let last = net.settle(
            &put!(position(&net, side, &["Sol Ring"], "cleanup"); "mayCast:{side}:Sol Ring" => 1),
        );
        assert_eq!(
            go_by_id(&net, &last, sym!("pass:{side}:cleanup")).at(sym!("mayCast:{side}:Sol Ring")),
            0.0
        );
    }
}

#[test]
fn with_jace_the_spell_is_exiled() {
    let net = net();
    for (side, foe) in SEATS {
        let marking = net.settle(&put!(position(&net, side, &["Lightning Bolt", "Sol Ring"], "main1"); "bf:{side}:{JACE}" => 1,
            "loyalty:{side}:{JACE}" => 5, "once:{side}:{JACE}" => 1, "perms:{side}" => 2));
        let mut minus = enabled(&net, &marking, "activate", JACE);
        minus.retain(|m| m.contains('>'));
        assert!(
            !minus.is_empty() && minus.iter().all(|m| m.ends_with(">Lightning Bolt")),
            "{minus:?}"
        );
        let after = go_by_id(&net, &marking, minus[0]);
        let bolt = enabled(&net, &after, "cast", "Lightning Bolt@flashback:granted")
            .into_iter()
            .find(|m| gives(&net.transitions.need(*m), sym!("lifeLost:{foe}")))
            .expect("the spell from the graveyard");
        assert_eq!(go_by_id(&net, &after, bolt).at(sym!("exile:{side}")), 1.0);
    }
}

#[test]
fn a_position_shows_the_permission() {
    let net = net();
    for (turn, card, exiled, place) in [
        (4_i64, "Sol Ring", false, Some("mayCast:me:Sol Ring")),
        (5, "Sol Ring", false, None),
        (4, "Lightning Bolt", true, Some("flash:me:Lightning Bolt")),
    ] {
        let mut permission = ir!({"action": "cast", "cardInstanceId": "a:1", "expiresAfterTurn": 4_i64, "normalCostsApply": true,
            "normalTimingApplies": true, "playerId": "a"});
        if exiled {
            permission =
                permission.with("exileInsteadOfGraveyard", ir!({"graveyard": "controller"}));
        }
        let there = ir!({"instanceId": "a:1", "definition": ir!({"name": card})});
        let marking = seen(
            &net,
            "a",
            ir!({"turnNumber": turn, "activePlayer": 0_i64, "step": "precombatMain", "stack": nothing(),
            "players": ir!([player("a").with("graveyard", ir!([there])), player("b")]), "permissions": ir!([permission])}),
        );
        let shown = [held(&marking, "mayCast:"), held(&marking, "flash:")].concat();
        assert_eq!(
            shown,
            place.map(Sym::new).into_iter().collect::<Vec<_>>(),
            "{card} on turn {turn}"
        );
    }
    assert_eq!(reported(&net, "edge:moves:graveyard->stack"), 0);
}
