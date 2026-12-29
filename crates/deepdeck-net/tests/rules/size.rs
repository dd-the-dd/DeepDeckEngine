//! Not a check: how many moves the nets of a few public decks hold (temporary, for the comparison with main's).

use super::*;
use deepdeck_net::stop::catching;

#[test]
fn how_many_moves_the_nets_hold() {
    let cards = Cards::read(include_str!("../fixtures/protections_ir.json"));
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
    let small = ["Giver of Runes", "Thalia, Guardian of Thraben", "Plains"];
    let with_minsc = [&lands[..], &["Minsc & Boo, Timeless Heroes"]].concat();
    let four = |names: &[&str]| cards.four(names);
    for (what, mine, theirs) in [
        ("Giver and Thalia, both", four(&small), four(&small)),
        ("white alone", four(&white), vec![]),
        ("lands alone, no Minsc", four(&lands), vec![]),
        ("lands alone, Minsc", four(&with_minsc), vec![]),
        ("white against white", four(&white), four(&white)),
        ("white against lands, no Minsc", four(&white), four(&lands)),
    ] {
        let started = std::time::Instant::now();
        let made = catching(|| {
            build_petri_net(&mine, &theirs, false, 0, Some(100_000), &Breath::default())
        });
        let said = made.map(|net| (net.transitions.len(), net.kinds.len(), net.places.len()));
        println!(
            "SIZE|{what}|{said:?}|{:.1} s",
            started.elapsed().as_secs_f64()
        );
    }
}
