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
            ("lands alone", four(&lands, birds), vec![]),
            ("white alone", four(&white, birds), vec![]),
            (
                "lands against Giver and Thalia",
                four(&lands, birds),
                four(&small, false),
            ),
        ] {
            let started = std::time::Instant::now();
            let made = catching(|| {
                build_petri_net(&mine, &theirs, false, 0, Some(150_000), &Breath::default())
            });
            let said = made.map(|net| (net.transitions.len(), net.kinds.len(), net.places.len()));
            println!(
                "SIZE|{what}|birds {birds}|{said:?}|{:.1} s",
                started.elapsed().as_secs_f64()
            );
        }
    }
}
