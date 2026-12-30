//! Casts the Engine refuses are no move of the net either: a line must not start with one.

use super::*;

const TEEG: &str = "Gaddock Teeg";
const ALTAR: &str = "Skirk Prospector";
const FLARE: &str = "Flare of Duplication";

fn sorcery(name: &str, cost: &str) -> Ir {
    ir!({"name": name, "typeLine": "Sorcery", "manaCost": cost, "rules": nothing()})
}

fn red(name: &str) -> Ir {
    ir!({"name": name, "typeLine": "Creature — Goblin", "manaCost": "{R}", "power": "1", "toughness": "1", "rules": nothing()})
}

fn net() -> Live {
    let deck = Cards::read(include_str!("../fixtures/refused_casts_ir.json"))
        .with(sorcery("Three", "{3}"))
        .with(sorcery("Four", "{4}"))
        .with(sorcery("Any", "{X}{G}"))
        .with(red("Raider"))
        .with(creature("Bear", "2"))
        .four_of_all();
    built(&deck, &deck)
}

#[test]
fn a_ban_on_noncreature_spells_reads_the_mana_value_and_the_x() {
    let net = net();
    for (side, _) in SEATS {
        for (_, keeper) in SEATS {
            let start = put!(with_mana(initial(&net, side, "main1"), side); "hand:{side}" => 4, "hand:{side}:Three" => 1,
                "hand:{side}:Four" => 1, "hand:{side}:Any" => 1, "hand:{side}:Raider" => 1);
            let there = put!(start.clone(); "bf:{keeper}:{TEEG}" => 1, "creatures:{keeper}" => 1, "perms:{keeper}" => 1);
            for (card, banned) in [
                ("Three", false),
                ("Four", true),
                ("Any", true),
                ("Raider", false),
            ] {
                let ways = |m: &Marking| moves(&net, &net.settle(m), "cast", side, card).len();
                assert!(ways(&start) > 0, "{side} {card}");
                assert_eq!(ways(&there) == 0, banned, "{side} {card}, {keeper}");
            }
        }
    }
}

#[test]
fn a_creature_sacrificed_for_mana_is_gone() {
    let net = net();
    for (side, _) in SEATS {
        let start = net.settle(
            &put!(initial(&net, side, "main1"); "bf:{side}:{ALTAR}" => 1, "bf:{side}:Raider" => 1,
            "bf:{side}:Bear" => 1, "creatures:{side}" => 3, "perms:{side}" => 3),
        );
        let there = |m: &Marking| [ALTAR, "Raider", "Bear"].map(|c| m.at(sym!("bf:{side}:{c}")));
        let mut left: Vec<[f64; 3]> = moves(&net, &start, "mana", side, ALTAR)
            .iter()
            .map(|t| {
                let after = go(&net, &start, t);
                assert_eq!(after.at(sym!("mana:{side}:R")), 1.0, "{}", t.id);
                assert_eq!(after.at(sym!("creatures:{side}")), 2.0, "{}", t.id);
                assert_eq!(after.at(sym!("perms:{side}")), 2.0, "{}", t.id);
                there(&after)
            })
            .collect();
        left.sort_by(|a, b| a.partial_cmp(b).expect("numbers"));
        // a Goblin, itself included, and no Bear
        assert_eq!(left, [[0.0, 1.0, 1.0], [1.0, 0.0, 1.0]]);
    }
}

#[test]
fn a_creature_sacrificed_for_it_gives_a_spell_no_target() {
    let net = net();
    for (side, _) in SEATS {
        let marking = put!(initial(&net, side, "main1"); "hand:{side}" => 1, "hand:{side}:{FLARE}" => 1, "bf:{side}:Raider" => 1,
            "creatures:{side}" => 1, "perms:{side}" => 1);
        let free: Vec<Sym> = moves(&net, &net.settle(&marking), "cast", side, FLARE)
            .iter()
            .map(|t| t.id)
            .collect();
        assert!(!free.is_empty(), "{side}: the creature pays for it");
        for id in free {
            assert!(net.needs_stack.contains(&id), "{id}");
        }
    }
}
