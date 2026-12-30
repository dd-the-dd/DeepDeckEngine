//! Temporary: how many moves the nets of a few public decks hold, with a card that enters as a copy and without.

use super::*;
use deepdeck_net::stop::catching;

#[test]
fn how_many_moves_the_nets_hold() {
    let all = Ir::parse(include_str!("../fixtures/size_ir.json")).expect("a fixture is JSON");
    let bird = serde_json::to_string(&compiled(copies::CARDS[0])).expect("a card");
    let bird = Ir::parse(&bird).expect("a card");
    let four = |names: &[&str], birds: bool| -> Vec<Ir> {
        let cards = names
            .iter()
            .map(|n| all.get("cards").get(n).clone())
            .chain(birds.then(|| bird.clone()));
        cards.flat_map(|c| vec![c; 4]).collect()
    };
    let small = ["Giver of Runes", "Thalia, Guardian of Thraben", "Plains"];
    let plain = [
        "Flickerwisp",
        "Phelia, Exuberant Shepherd",
        "Recruiter of the Guard",
        "Skyclave Apparition",
        "Stoneforge Mystic",
        "Thalia, Guardian of Thraben",
        "Karakas",
        "Plains",
        "Wasteland",
    ];
    let white = [
        "Aether Vial",
        "Batterskull",
        "Flickerwisp",
        "Giver of Runes",
        "Karakas",
        "Plains",
        "Phelia, Exuberant Shepherd",
        "Recruiter of the Guard",
        "Skyclave Apparition",
        "Solitude",
        "Stoneforge Mystic",
        "Swords to Plowshares",
        "Thalia, Guardian of Thraben",
        "Wasteland",
        "White Orchid Phantom",
        "Witch Enchanter // Witch-Blessed Meadow",
    ];
    let lands = [
        "Elvish Reclaimer",
        "Undermountain Adventurer",
        "Crop Rotation",
        "Life from the Loam",
        "Mox Diamond",
        "Shadowspear",
        "Dryad Arbor",
        "Bojuka Bog",
        "Dark Depths",
        "Forest",
        "Sejiri Steppe",
        "Taiga",
        "Thespian's Stage",
        "Wasteland",
        "Wooded Foothills",
    ];
    for birds in [false, true] {
        for (what, mine, theirs) in [
            (
                "Giver and Thalia, both",
                four(&small, birds),
                four(&small, false),
            ),
            ("no protection, alone", four(&plain, birds), vec![]),
            (
                "no protection, both",
                four(&plain, birds),
                four(&plain, false),
            ),
            ("lands alone", four(&lands, birds), vec![]),
            ("white alone", four(&white, birds), vec![]),
            (
                "lands against Giver and Thalia",
                four(&lands, birds),
                four(&small, false),
            ),
        ] {
            let started = std::time::Instant::now();
            let most = if what.contains("both")
                || what.contains("alone") && what != "white alone"
                || what == "lands alone"
            {
                3_000_000
            } else {
                150_000
            };
            let made = catching(|| {
                build_petri_net(&mine, &theirs, false, 0, Some(most), &Breath::default())
            });
            let said = made
                .as_ref()
                .map(|net| (net.transitions.len(), net.kinds.len(), net.places.len()));
            println!(
                "SIZE|{what}|birds {birds}|{said:?}|{:.1} s",
                started.elapsed().as_secs_f64()
            );
            let Ok(net) = made else { continue };
            let mut parts: std::collections::BTreeMap<(String, bool, bool), usize> =
                Default::default();
            for t in net.transitions.values() {
                let key = (
                    t.kind.to_string(),
                    t.id.contains(" <- "),
                    t.id.contains("Mockingbird"),
                );
                *parts.entry(key).or_default() += 1;
            }
            let mut parts: Vec<_> = parts.into_iter().collect();
            parts.sort_by_key(|p| std::cmp::Reverse(p.1));
            println!(
                "PARTS|{what}|birds {birds}|{:?}",
                &parts[..parts.len().min(16)]
            );
            let mut kinds: Vec<String> =
                net.kinds.keys().map(|(s, k)| format!("{s}:{k}")).collect();
            kinds.sort();
            println!("KINDS|{what}|birds {birds}|{}", kinds.join(", "));
        }
    }
}

#[test]
fn which_cards_of_the_family_are_read() {
    let family = [
        (
            "Phantasmal Image",
            "Creature — Illusion",
            "{1}{U}",
            "0/0",
            "You may have this creature enter as a copy of any creature on the battlefield, except it's an Illusion in addition to its other types and it has \"When this creature becomes the target of a spell or ability, sacrifice it.\"",
        ),
        (
            "Clone",
            "Creature — Shapeshifter",
            "{3}{U}",
            "0/0",
            "You may have this creature enter as a copy of any creature on the battlefield.",
        ),
        (
            "Phyrexian Metamorph",
            "Artifact Creature — Phyrexian Shapeshifter",
            "{3}{U/P}",
            "0/0",
            "({U/P} can be paid with either {U} or 2 life.)\nYou may have this creature enter as a copy of any artifact or creature on the battlefield, except it's an artifact in addition to its other types.",
        ),
        (
            "Sakashima of a Thousand Faces",
            "Legendary Creature — Human Rogue",
            "{3}{U}",
            "3/1",
            "You may have Sakashima enter as a copy of another creature you control, except it has Sakashima's other abilities.\nThe \"legend rule\" doesn't apply to permanents you control.\nPartner (You can have two commanders if both have partner.)",
        ),
        (
            "Sakashima the Impostor",
            "Legendary Creature — Human Rogue",
            "{2}{U}{U}",
            "3/1",
            "You may have Sakashima enter as a copy of any creature on the battlefield, except its name is Sakashima the Impostor, it's legendary in addition to its other types, and it has \"{2}{U}{U}: Return this creature to its owner's hand at the beginning of the next end step.\"",
        ),
        (
            "Spark Double",
            "Creature — Illusion",
            "{3}{U}",
            "0/0",
            "You may have this creature enter as a copy of a creature or planeswalker you control, except it enters with an additional +1/+1 counter on it if it's a creature, it enters with an additional loyalty counter on it if it's a planeswalker, and it isn't legendary.",
        ),
        (
            "Glasspool Mimic",
            "Creature — Shapeshifter Rogue",
            "{2}{U}",
            "0/0",
            "You may have this creature enter as a copy of a creature you control, except it's a Shapeshifter Rogue in addition to its other types.",
        ),
        (
            "Evil Twin",
            "Creature — Shapeshifter",
            "{2}{U}{B}",
            "0/0",
            "You may have this creature enter as a copy of any creature on the battlefield, except it has \"{U}{B}, {T}: Destroy target creature with the same name as this creature.\"",
        ),
        (
            "Stunt Double",
            "Creature — Shapeshifter",
            "{3}{U}",
            "0/0",
            "Flash\nYou may have this creature enter as a copy of any creature on the battlefield.",
        ),
        (
            "Clever Impersonator",
            "Creature — Shapeshifter",
            "{2}{U}{U}",
            "0/0",
            "You may have this creature enter as a copy of any nonland permanent on the battlefield.",
        ),
        (
            "Copy Artifact",
            "Enchantment",
            "{1}{U}",
            "",
            "You may have this enchantment enter as a copy of any artifact on the battlefield, except it's an enchantment in addition to its other types.",
        ),
        (
            "Body Double",
            "Creature — Shapeshifter",
            "{4}{U}",
            "0/0",
            "You may have this creature enter as a copy of any creature card in a graveyard.",
        ),
        (
            "Altered Ego",
            "Creature — Shapeshifter",
            "{X}{2}{G}{U}",
            "0/0",
            "This spell can't be countered.\nYou may have this creature enter as a copy of any creature on the battlefield, except it enters with X additional +1/+1 counters on it.",
        ),
        (
            "Vesuva",
            "Land",
            "",
            "",
            "You may have this land enter tapped as a copy of any land on the battlefield.",
        ),
    ];
    let made = |card: Printed| -> (usize, Option<Ir>) {
        let (name, type_line, cost, size, text) = card;
        let (power, toughness) = size
            .split_once('/')
            .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())));
        let done = compile_playable_card(PlayableCardInput {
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
                oracle_text: Some(text.into()),
                layout: None,
                faces: vec![],
            },
        });
        match done {
            Ok(card) => {
                let json = serde_json::to_string(&card.card).expect("a card");
                (card.unexecutable_rule_count as usize, Ir::parse(&json).ok())
            }
            Err(_) => (usize::MAX, None),
        }
    };
    let others: Vec<Ir> = copies::CARDS[1..5]
        .iter()
        .map(|c| made(*c).1.expect("a card"))
        .collect();
    for card in family {
        let (left, definition) = made(card);
        let Some(definition) = definition else {
            println!("FAMILY|{}|not compiled", card.0);
            continue;
        };
        let mine: Vec<Ir> = std::iter::once(definition.clone())
            .chain(others.clone())
            .collect();
        let net = build_petri_net(&mine, &others, false, 0, None, &Breath::default());
        let mut copied: Vec<String> = net
            .transitions
            .values()
            .filter(|t| t.is("cast") && t.told("copies").truthy())
            .map(|t| format!("{} {}", t.told("copiesOf").text(), t.told("copies").text()))
            .collect();
        copied.sort();
        copied.dedup();
        let said: Vec<String> = net
            .unclassified
            .iter()
            .filter(|(k, _)| k.contains("ntersAsCopy") || k.contains("opy"))
            .map(|(k, n)| format!("{k} {n}"))
            .collect();
        println!(
            "FAMILY|{}|not executable {left}|{}|{copied:?}|{said:?}|{}",
            card.0,
            deepdeck_net::build::copies::copying(&definition).is_some(),
            definition.get("rules").json(false)
        );
    }
}
