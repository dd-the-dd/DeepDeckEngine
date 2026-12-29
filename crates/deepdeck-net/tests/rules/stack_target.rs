use super::*;

const COUNTERS: [&str; 4] = ["Force of Will", "Daze", "Flusterstorm", "Stifle"];

fn net() -> Live {
    let deck = Cards::read(include_str!("../fixtures/stack_target_ir.json"))
        .with(basic("Island"))
        .four_of_all();
    built(&deck, &deck)
}

fn hand(net: &Live, side: &str, card: &str) -> Marking {
    put!(initial(net, side, "main1"); "hand:{side}:{card}" => 1, "hand:{side}:Brainstorm" => 1, "hand:{side}" => 2, "mana:{side}" => 6,
         "mana:{side}:U" => 6, "bf:{side}:Island" => 1, "lands:{side}" => 1, "perms:{side}" => 1)
}

/// The casts with a target now: those whose target must be on the stack are named apart (`needs_stack`).
fn casts(net: &Live, marking: &Marking, side: &str, card: &str) -> Vec<Sym> {
    moves(net, marking, "cast", side, card)
        .iter()
        .map(|t| t.id)
        .filter(|id| !net.needs_stack.contains(id))
        .collect()
}

#[test]
fn no_way_to_cast_it_with_an_empty_stack() {
    let net = net();
    for (side, _) in SEATS {
        for card in COUNTERS {
            let marking = net.settle(&hand(&net, side, card));
            assert_eq!(casts(&net, &marking, side, card), [] as [Sym; 0], "{card}");
            assert!(
                casts(&net, &marking, side, "Brainstorm").contains(&sym!("cast:{side}:Brainstorm"))
            );
        }
    }
    assert!(reported(&net, "target:ownSpell") > 0); // the caster's own spell, a legal target, is reported
}

#[test]
fn an_ability_the_net_has_waiting_is_a_target() {
    let net = net();
    for (side, foe) in SEATS {
        let marking =
            put!(net.settle(&hand(&net, side, "Stifle")); "trig:{foe}:Orcish Bowmasters:1" => 1);
        assert_eq!(
            casts(&net, &marking, side, "Stifle"),
            [sym!("cast:{side}:Stifle@trig:{foe}:Orcish Bowmasters:1")]
        );
    }
}

#[test]
fn a_spell_with_another_mode_stays_a_choice() {
    let net = net();
    let marking = net.settle(&put!(hand(&net, "me", "Prismari Charm"); "mana:me:R" => 1));
    assert!(!casts(&net, &marking, "me", "Prismari Charm").is_empty());
}
