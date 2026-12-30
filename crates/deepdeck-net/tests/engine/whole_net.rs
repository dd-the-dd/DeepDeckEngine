//! A print of whole nets, in their order: to compare two versions of the builder (read in the log, never merged).

use super::*;
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hasher};
use std::io::Write;

const FIXTURES: [(&str, &str); 23] = [
    (
        "attack_trigger_ir",
        include_str!("../fixtures/attack_trigger_ir.json"),
    ),
    (
        "attacked_this_turn_ir",
        include_str!("../fixtures/attacked_this_turn_ir.json"),
    ),
    (
        "convoke_delve_ir",
        include_str!("../fixtures/convoke_delve_ir.json"),
    ),
    (
        "counters_then_counted_ir",
        include_str!("../fixtures/counters_then_counted_ir.json"),
    ),
    (
        "enter_target_ir",
        include_str!("../fixtures/enter_target_ir.json"),
    ),
    ("escape_ir", include_str!("../fixtures/escape_ir.json")),
    (
        "free_spells_ir",
        include_str!("../fixtures/free_spells_ir.json"),
    ),
    (
        "graveyard_permission_ir",
        include_str!("../fixtures/graveyard_permission_ir.json"),
    ),
    (
        "hand_exile_ir",
        include_str!("../fixtures/hand_exile_ir.json"),
    ),
    (
        "land_mana_ir",
        include_str!("../fixtures/land_mana_ir.json"),
    ),
    (
        "life_this_turn_ir",
        include_str!("../fixtures/life_this_turn_ir.json"),
    ),
    (
        "mana_condition_ir",
        include_str!("../fixtures/mana_condition_ir.json"),
    ),
    (
        "may_put_from_hand_ir",
        include_str!("../fixtures/may_put_from_hand_ir.json"),
    ),
    (
        "one_spell_ir",
        include_str!("../fixtures/one_spell_ir.json"),
    ),
    (
        "optional_actions_ir",
        include_str!("../fixtures/optional_actions_ir.json"),
    ),
    (
        "protections_ir",
        include_str!("../fixtures/protections_ir.json"),
    ),
    (
        "refused_casts_ir",
        include_str!("../fixtures/refused_casts_ir.json"),
    ),
    (
        "stack_target_ir",
        include_str!("../fixtures/stack_target_ir.json"),
    ),
    (
        "static_conditions_ir",
        include_str!("../fixtures/static_conditions_ir.json"),
    ),
    ("suspend_ir", include_str!("../fixtures/suspend_ir.json")),
    (
        "sweep_condition_ir",
        include_str!("../fixtures/sweep_condition_ir.json"),
    ),
    (
        "tax_per_spell_ir",
        include_str!("../fixtures/tax_per_spell_ir.json"),
    ),
    (
        "token_names_ir",
        include_str!("../fixtures/token_names_ir.json"),
    ),
];
const COMPILED: [Printed; 7] = [
    (
        "Giver of Runes",
        "Creature — Kor Cleric",
        "{W}",
        "1/2",
        "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
    ),
    ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", ""),
    (
        "Warden",
        "Artifact Creature — Golem",
        "{3}",
        "3/3",
        "Protection from red",
    ),
    (
        "Flying Gear",
        "Artifact — Equipment",
        "{1}",
        "",
        "Equipped creature gets +1/+1 and has flying.\nEquip {5}",
    ),
    (
        "Plain Gear",
        "Artifact — Equipment",
        "{1}",
        "",
        "Equipped creature gets +1/+1.\nEquip {5}",
    ),
    (
        "Wings",
        "Enchantment — Aura",
        "{U}",
        "",
        "Enchant creature\nEnchanted creature gets +1/+1 and has flying.",
    ),
    ("Swamp", "Basic Land — Swamp", "", "", ""),
];

fn add(hash: &mut DefaultHasher, held: &impl Debug) {
    hash.write(format!("{held:?}").as_bytes());
}
fn print(name: &str, net: &deepdeck_net::PetriNet) {
    let (mut moves, mut places, mut rest) = (
        DefaultHasher::new(),
        DefaultHasher::new(),
        DefaultHasher::new(),
    );
    for t in net.transitions.values() {
        add(&mut moves, t);
    }
    add(&mut places, &net.places);
    for ((side, kind), info) in net.kinds.iter() {
        add(&mut rest, &info.to_ir(*side, *kind));
    }
    add(&mut rest, &net.unclassified);
    add(&mut rest, &net.equipment);
    add(&mut rest, &net.pairs);
    add(&mut rest, &net.families);
    let mut whole = DefaultHasher::new();
    whole.write(net.to_ir().json(false).as_bytes());
    let _ = writeln!(
        std::io::stderr(),
        "WHOLE NET|{name}|whole {:016x}|{} moves {:016x}|{} places {:016x}|{} kinds and the rest {:016x}",
        whole.finish(),
        net.transitions.len(),
        moves.finish(),
        net.places.len(),
        places.finish(),
        net.kinds.len(),
        rest.finish(),
    );
}

#[test]
fn whole_nets_in_their_order() {
    let table = Table::new(&COMPILED, &COMPILED);
    print("compiled", &table.net);
    for (name, text) in FIXTURES {
        let held = Ir::parse(text).expect("a fixture is JSON");
        let cards = held.get("cards").entries().iter();
        let deck: Vec<Ir> = cards.map(|(_, card)| card.clone()).collect();
        // (a few cards at a time: a whole fixture may be a large net)
        for (at, some) in deck.chunks(8).enumerate() {
            let net = build_petri_net(some, some, false, 0, None, &Breath::default());
            print(&format!("{name} {at}"), &net);
        }
    }
}

const TAXES: [Printed; 17] = [
    (
        "Thalia, Guardian of Thraben",
        "Legendary Creature — Human Soldier",
        "{1}{W}",
        "2/1",
        "First strike\nNoncreature spells cost {1} more to cast.",
    ),
    (
        "Mother of Runes",
        "Creature — Human Cleric",
        "{W}",
        "1/1",
        "{T}: Target creature you control gains protection from the color of your choice until end of turn.",
    ),
    (
        "Giver of Runes",
        "Creature — Kor Cleric",
        "{W}",
        "1/2",
        "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
    ),
    (
        "Stoneforge Mystic",
        "Creature — Kor Artificer",
        "{1}{W}",
        "1/2",
        "When this creature enters, you may search your library for an Equipment card, reveal it, put it into your hand, then shuffle.\n{1}{W}, {T}: You may put an Equipment card from your hand onto the battlefield.",
    ),
    (
        "Flickerwisp",
        "Creature — Elemental",
        "{1}{W}{W}",
        "3/1",
        "Flying\nWhen this creature enters, exile another target permanent. Return that card to the battlefield under its owner's control at the beginning of the next end step.",
    ),
    (
        "Recruiter of the Guard",
        "Creature — Human Soldier",
        "{2}{W}",
        "1/1",
        "When this creature enters, you may search your library for a creature card with toughness 2 or less, reveal it, put it into your hand, then shuffle.",
    ),
    (
        "Phelia, Exuberant Shepherd",
        "Legendary Creature — Dog",
        "{1}{W}",
        "2/2",
        "Flash\nWhenever Phelia attacks, exile up to one other target nonland permanent. At the beginning of the next end step, return that card to the battlefield under its owner's control. If it entered under your control, put a +1/+1 counter on Phelia.",
    ),
    (
        "Solitude",
        "Creature — Elemental Incarnation",
        "{3}{W}{W}",
        "3/2",
        "Flash\nLifelink\nWhen this creature enters, exile up to one other target creature. That creature's controller gains life equal to its power.\nEvoke—Exile a white card from your hand.",
    ),
    (
        "Batterskull",
        "Artifact — Equipment",
        "{5}",
        "",
        "Living weapon (When this Equipment enters, create a 0/0 black Phyrexian Germ creature token, then attach this to it.)\nEquipped creature gets +4/+4 and has vigilance and lifelink.\n{3}: Return this Equipment to its owner's hand.\nEquip {5}",
    ),
    (
        "Umezawa's Jitte",
        "Legendary Artifact — Equipment",
        "{2}",
        "",
        "Whenever equipped creature deals combat damage, put two charge counters on Umezawa's Jitte.\nRemove a charge counter from Umezawa's Jitte: Choose one —\n• Equipped creature gets +2/+2 until end of turn.\n• Target creature gets -1/-1 until end of turn.\n• You gain 2 life.\nEquip {2}",
    ),
    (
        "Kaldra Compleat",
        "Legendary Artifact — Equipment",
        "{7}",
        "",
        "Living weapon\nIndestructible\nEquipped creature gets +5/+5 and has first strike, trample, indestructible, haste, and \"Whenever this creature deals combat damage to a creature, exile that creature.\"\nEquip {7}",
    ),
    (
        "Swords to Plowshares",
        "Instant",
        "{W}",
        "",
        "Exile target creature. Its controller gains life equal to its power.",
    ),
    (
        "Aether Vial",
        "Artifact",
        "{1}",
        "",
        "At the beginning of your upkeep, you may put a charge counter on this artifact.\n{T}: You may put a creature card with mana value equal to the number of charge counters on this artifact from your hand onto the battlefield.",
    ),
    (
        "Karakas",
        "Legendary Land",
        "",
        "",
        "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
    ),
    (
        "Wasteland",
        "Land",
        "",
        "",
        "{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target nonbasic land.",
    ),
    (
        "Rishadan Port",
        "Land",
        "",
        "",
        "{T}: Add {C}.\n{1}, {T}: Tap target land.",
    ),
    ("Plains", "Basic Land — Plains", "", "", "({T}: Add {W}.)"),
];
const BREAKFAST: [Printed; 17] = [
    (
        "Cephalid Illusionist",
        "Creature — Octopus Wizard",
        "{1}{U}",
        "1/1",
        "Whenever this creature becomes the target of a spell or ability, mill three cards.\n{2}{U}, {T}: Prevent all combat damage that would be dealt to and dealt by target creature you control this turn.",
    ),
    (
        "Nomads en-Kor",
        "Creature — Kor Nomad Soldier",
        "{W}",
        "1/1",
        "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead.",
    ),
    (
        "Shuko",
        "Artifact — Equipment",
        "{1}",
        "",
        "Equipped creature gets +1/+0.\nEquip {0} ({0}: Attach to target creature you control. Equip only as a sorcery.)",
    ),
    (
        "Stoneforge Mystic",
        "Creature — Kor Artificer",
        "{1}{W}",
        "1/2",
        "When this creature enters, you may search your library for an Equipment card, reveal it, put it into your hand, then shuffle.\n{1}{W}, {T}: You may put an Equipment card from your hand onto the battlefield.",
    ),
    (
        "Narcomoeba",
        "Creature — Illusion",
        "{1}{U}",
        "1/1",
        "Flying\nWhen this card is put into your graveyard from your library, you may put it onto the battlefield.",
    ),
    (
        "Thassa's Oracle",
        "Creature — Merfolk Wizard",
        "{U}{U}",
        "1/3",
        "When this creature enters, look at the top X cards of your library, where X is your devotion to blue. Put up to one of them on top of your library and the rest on the bottom of your library in a random order. If X is greater than or equal to the number of cards in your library, you win the game. (Each {U} in the mana costs of permanents you control counts toward your devotion to blue.)",
    ),
    (
        "Dread Return",
        "Sorcery",
        "{2}{B}{B}",
        "",
        "Return target creature card from your graveyard to the battlefield.\nFlashback—Sacrifice three creatures. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
    ),
    (
        "Cabal Therapy",
        "Sorcery",
        "{B}",
        "",
        "Choose a nonland card name. Target player reveals their hand and discards all cards with that name.\nFlashback—Sacrifice a creature. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
    ),
    (
        "Brainstorm",
        "Instant",
        "{U}",
        "",
        "Draw three cards, then put two cards from your hand on top of your library in any order.",
    ),
    (
        "Ponder",
        "Sorcery",
        "{U}",
        "",
        "Look at the top three cards of your library, then put them back in any order. You may shuffle.\nDraw a card.",
    ),
    (
        "Force of Will",
        "Instant",
        "{3}{U}{U}",
        "",
        "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
    ),
    (
        "Swords to Plowshares",
        "Instant",
        "{W}",
        "",
        "Exile target creature. Its controller gains life equal to its power.",
    ),
    (
        "Aether Vial",
        "Artifact",
        "{1}",
        "",
        "At the beginning of your upkeep, you may put a charge counter on this artifact.\n{T}: You may put a creature card with mana value equal to the number of charge counters on this artifact from your hand onto the battlefield.",
    ),
    (
        "Umezawa's Jitte",
        "Legendary Artifact — Equipment",
        "{2}",
        "",
        "Whenever equipped creature deals combat damage, put two charge counters on Umezawa's Jitte.\nRemove a charge counter from Umezawa's Jitte: Choose one —\n• Equipped creature gets +2/+2 until end of turn.\n• Target creature gets -1/-1 until end of turn.\n• You gain 2 life.\nEquip {2}",
    ),
    (
        "Tundra",
        "Land — Plains Island",
        "",
        "",
        "({T}: Add {W} or {U}.)",
    ),
    (
        "Underground Sea",
        "Land — Island Swamp",
        "",
        "",
        "({T}: Add {U} or {B}.)",
    ),
    ("Island", "Basic Land — Island", "", "", "({T}: Add {U}.)"),
];

/// These cards as the net reads them, whatever lines the Engine does not play yet.
fn read((name, type_line, cost, size, text): Printed, more: &str) -> Ir {
    let (power, toughness) = size
        .split_once('/')
        .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())));
    let card = PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: Some(cost.into()),
            oracle_text: Some(format!("{text}{more}")),
            layout: None,
            faces: vec![],
        },
    };
    let made = compile_playable_card(card).unwrap_or_else(|error| panic!("{name}: {error}"));
    Ir::parse(&serde_json::to_string(&made.card).expect("a card")).expect("a card")
}
/// Four copies of each, two of an Equipment. `told`: an Equipment that gives no keyword gives one, so that its wearer is told
/// apart from the others of its kind.
fn deck(cards: &[Printed], told: bool, gears: bool) -> Vec<Ir> {
    let mut deck = vec![];
    for card in cards {
        let gear = card.1.contains("Equipment");
        if gear && !gears {
            continue;
        }
        let plain = ["Shuko", "Umezawa's Jitte"].contains(&card.0);
        let more = if told && plain {
            "\nEquipped creature has menace."
        } else {
            ""
        };
        deck.extend(vec![read(*card, more); if gear { 2 } else { 4 }]);
    }
    deck
}
#[test]
fn the_size_and_the_time() {
    let mut rows = vec![];
    for (name, told, gears) in [
        ("no gear", false, false),
        ("as printed", false, true),
        ("wearer told apart", true, true),
    ] {
        for (deck_name, cards) in [("taxes", &TAXES[..]), ("breakfast", &BREAKFAST[..])] {
            rows.push((format!("{deck_name}, {name}"), deck(cards, told, gears)));
        }
    }
    for (name, cards) in &rows {
        let mut times = vec![];
        let mut last = None;
        for _ in 0..3 {
            let start = std::time::Instant::now();
            last = Some(build_petri_net(
                cards,
                cards,
                false,
                0,
                None,
                &Breath::default(),
            ));
            times.push(start.elapsed().as_millis());
        }
        times.sort_unstable();
        let net = last.expect("built");
        print(name, &net);
        let _ = writeln!(
            std::io::stderr(),
            "BUILD|{name}|{} ms|{:?}",
            times[1],
            times
        );
    }
}
