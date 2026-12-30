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
