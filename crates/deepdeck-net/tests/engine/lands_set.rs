//! "Nonbasic lands are Mountains" (CR 305.7): what such a land no longer does while the permanent that says it is there, what
//! it still does, and what comes back once that permanent has left: the same in the Engine and in the net.

use super::granted_mana::paid;
use super::lasting::{Scene, deck, has, idle, same};
use super::whole_cards::ends;
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const MOON: Printed = (
    "Blood Moon",
    "Enchantment",
    "{2}{R}",
    "",
    "Nonbasic lands are Mountains.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "");
const FADE: Printed = (
    "Plain Fade",
    "Instant",
    "{W}",
    "",
    "Destroy target enchantment.",
);
const BALM: Printed = ("Plain Balm", "Instant", "{W}", "", "You gain 3 life.");
const RED: Printed = ("Red Ray", "Instant", "{R}", "", "You gain 1 life.");
const GREEN: Printed = ("Green Ray", "Instant", "{G}", "", "You gain 1 life.");
const VOID: Printed = ("Void Ray", "Instant", "{C}", "", "You gain 1 life.");
const SHRINE: Printed = (
    "Plain Shrine",
    "Land",
    "",
    "",
    "{T}: Add {G}.\nWhen this land enters, you gain 1 life.",
);
const GARDEN: Printed = (
    "Plain Garden",
    "Land",
    "",
    "",
    "{T}: Add {G}.\nWhenever a land you control enters, you gain 1 life.",
);
const VAULT: Printed = (
    "Plain Vault",
    "Land",
    "",
    "",
    "{T}: Add {C}.\nWhenever you cast a spell, you gain 1 life.",
);
const PLAZA: Printed = (
    "Plain Plaza",
    "Land",
    "",
    "",
    "{T}: Add {C}.\nChannel — {1}, Discard this card: You gain 2 life.",
);
const DEPTHS: Printed = (
    "Dark Depths",
    "Legendary Snow Land",
    "",
    "",
    "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
);
const SAGA: Printed = (
    "Urza's Saga",
    "Enchantment Land — Urza's Saga",
    "",
    "",
    "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — This Saga gains \"{T}: Add {C}.\"\nII — This Saga gains \"{2}, {T}: Create a 0/0 colorless Construct artifact creature token with 'This token gets +1/+1 for each artifact you control.'\"\nIII — Search your library for an artifact card with mana cost {0} or {1}, put it onto the battlefield, then shuffle.",
);

const BOG: Printed = (
    "Plain Bog",
    "Land",
    "",
    "",
    "This land enters tapped.\n{T}: Add {G}.",
);
const CRYPT: Printed = (
    "Plain Crypt",
    "Land — Swamp Forest",
    "",
    "",
    "As this land enters, you may pay 2 life. If you don't, it enters tapped.",
);
const CATACOMB: Printed = (
    "Plain Catacomb",
    "Land",
    "",
    "",
    "This land enters tapped unless you control a Swamp.\n{T}: Add {G}.",
);
const SEARCH: Printed = (
    "Plain Search",
    "Sorcery",
    "{W}",
    "",
    "Search your library for a land card, put it onto the battlefield tapped, then shuffle.",
);
const MAGUS: Printed = (
    "Magus of the Moon",
    "Creature — Human Wizard",
    "{2}{R}",
    "2/2",
    "Nonbasic lands are Mountains.",
);
const HARBINGER: Printed = (
    "Harbinger of the Seas",
    "Creature — Merfolk Wizard",
    "{1}{U}{U}",
    "2/2",
    "Nonbasic lands are Islands.",
);
const MOONS: [&str; 3] = ["Blood Moon", "Magus of the Moon", "Harbinger of the Seas"];

fn table() -> Table {
    let cards = [
        MOON, FOREST, FADE, BALM, RED, GREEN, VOID, SHRINE, GARDEN, VAULT, PLAZA, DEPTHS, SAGA,
        BOG, CRYPT, CATACOMB, MAGUS, HARBINGER,
    ];
    Table::new(&deck(&cards), &deck(&cards))
}
fn board(names: &[&str]) -> Vec<Value> {
    let each = names.iter().enumerate();
    each.map(|(n, name)| at(name, json!({"localId": format!("{name} {n}")})))
        .collect()
}
/// The same end in both, with that life.
fn life(table: &Table, scene: &Scene, name: &str, after: u32) {
    let (engine, net) = ends(table, &scene.position(), name, 0, &["life:me"]);
    assert_eq!(net, engine, "{name}");
    let expected = BTreeSet::from([vec![format!("life:me={after}")]]);
    assert_eq!(engine, expected, "{name}");
}

#[test]
fn their_triggers_are_silent() {
    let table = table();
    for (moon, shrine, garden, balm) in [(false, 22, 21, 24), (true, 20, 20, 23)] {
        let foes = board(if moon { &["Blood Moon"] } else { &[] });
        let scene = Scene {
            pool: &["W"],
            hand: &["Plain Shrine", "Forest", "Plain Balm"],
            mine: board(&["Plain Garden", "Plain Vault"]),
            foes,
            ..Scene::default()
        };
        // the land that enters, then those that notice a land or a spell
        life(&table, &scene, "Plain Shrine", shrine);
        life(&table, &scene, "Forest", garden);
        life(&table, &scene, "Plain Balm", balm);
    }
}

#[test]
fn what_a_land_does_from_the_hand_stays() {
    let table = table();
    let scene = Scene {
        pool: &["W"],
        hand: &["Plain Plaza"],
        foes: board(&["Blood Moon"]),
        ..Scene::default()
    };
    assert!(has(&same(&table, &scene), "activate Plain Plaza"));
}

/// What I may cast with the mana of my permanents once I played those cards, one after the other: the same in both.
fn cast_after(table: &Table, scene: &Scene, plays: &[&str]) -> BTreeSet<String> {
    let mut plays = plays.iter();
    let (state, request) = table.play(&scene.position(), |state, request| {
        let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
        if !mine || !state.stack.is_empty() {
            return Some(idle(request));
        }
        let name = plays.next()?;
        let found = request.options.iter().position(|o| {
            let id = o.card_instance_id.as_ref();
            matches!(o.kind, ActionKind::CastSpell | ActionKind::PlayLand)
                && id.is_some_and(|id| name_of(state, id) == *name)
        });
        Some(found.unwrap_or_else(|| panic!("{name} may not be played")))
    });
    let engine = offered(&state, &request);
    let net = table.whole(|| paid(table.net(), &table.marking(&state, "me")));
    assert_eq!(net, engine, "after {plays:?}");
    engine
}

/// The enchantment leaves: the lands are again what they are.
#[test]
fn all_of_it_comes_back() {
    let table = table();
    let scene = Scene {
        pool: &["W"],
        hand: &["Plain Fade", "Red Ray", "Green Ray"],
        mine: board(&["Plain Garden"]),
        foes: board(&["Blood Moon"]),
        ..Scene::default()
    };
    let before = cast_after(&table, &scene, &[]);
    assert!(has(&before, "cast Red Ray") && !has(&before, "cast Green Ray"));
    let after = cast_after(&table, &scene, &["Plain Fade"]);
    assert!(!has(&after, "cast Red Ray") && has(&after, "cast Green Ray"));
}

#[test]
fn a_legendary_land_without_its_counters() {
    let table = table();
    let depths = |ice: u32| {
        at(
            DEPTHS.0,
            json!({"localId": "depths", "counters": {"ice": ice}}),
        )
    };
    let places = ["creatures:me", "lands:me", "gy:me", "gy:opponent"];
    let scene = |ice: u32| Scene {
        pool: &["W"],
        hand: &["Plain Fade", "Plain Balm"],
        mine: vec![depths(ice)],
        foes: board(&["Blood Moon"]),
        ..Scene::default()
    };
    for (name, ice, creatures) in [
        ("Plain Balm", 0, 0),
        ("Plain Fade", 0, 1),
        ("Plain Fade", 3, 0),
    ] {
        let (engine, net) = ends(&table, &scene(ice).position(), name, 0, &places);
        assert_eq!(net, engine, "{name}, {ice} counters");
        let made = format!("creatures:me={creatures}");
        assert!(engine.iter().all(|end| end.contains(&made)), "{engine:?}");
    }
    // its other ability
    let three = Scene {
        pool: &["W", "W", "W"],
        ..scene(3)
    };
    assert!(!has(&same(&table, &three), "activate Dark Depths"));
}

/// A Saga keeps the ability a chapter gave it.
#[test]
fn a_saga_that_is_a_mountain() {
    let table = table();
    let scene = Scene {
        pool: &["R", "R", "R"],
        hand: &["Urza's Saga", "Blood Moon", "Red Ray", "Void Ray"],
        ..Scene::default()
    };
    let after = cast_after(&table, &scene, &["Urza's Saga", "Blood Moon"]);
    let rays = ["cast Red Ray", "cast Void Ray"].map(str::to_string);
    assert_eq!(after, BTreeSet::from(rays));
}

/// CR 614.12: a land enters as it will be there, without what its text says of its entry.
#[test]
fn they_enter_as_what_they_will_be() {
    let table = table();
    for moon in [&[][..], &MOONS[..1], &MOONS[1..2], &MOONS[2..], &MOONS[..2]] {
        for (land, swamps) in [
            ("Plain Bog", 0),
            ("Plain Crypt", 0),
            ("Plain Catacomb", 0),
            ("Plain Catacomb", 1),
            ("Dark Depths", 0),
            ("Urza's Saga", 0),
        ] {
            let scene = Scene {
                pool: &["W"],
                hand: &[land, "Plain Balm"],
                mine: board(&["Swamp"][..swamps]),
                foes: board(moon),
                ..Scene::default()
            };
            let places = ["bf", "tapped"].map(|zone| format!("{zone}:me:{land}"));
            let counters = [format!("pctr:me:{land}:ice"), format!("lore:me:{land}:1")];
            let places: Vec<&str> = places.iter().chain(&counters).map(String::as_str).collect();
            let places = [&places[..], &["life:me", "lands:me"]].concat();
            let (engine, net) = ends(&table, &scene.position(), land, 0, &places);
            assert_eq!(net, engine, "{land} beside {moon:?}");
            if !moon.is_empty() {
                let entered = format!("bf:me:{land}=1");
                let bare = |end: &Vec<String>| {
                    end.contains(&entered) && end.contains(&"life:me=20".to_string())
                };
                assert!(engine.iter().all(bare), "{engine:?}");
                assert!(!format!("{engine:?}").contains("ice=10"), "{engine:?}");
            }
        }
    }
}

/// What an effect puts there tapped still is.
#[test]
fn one_put_there_tapped_is_tapped() {
    let table = Table::new(
        &[deck(&[MOON, SEARCH]), vec![BOG; 4]].concat(),
        &deck(&[MOON]),
    );
    let mut position = Scene {
        pool: &["W"],
        hand: &["Plain Search"],
        foes: board(&["Blood Moon"]),
        ..Scene::default()
    }
    .position();
    let library = json!([{"definitionId": "Plain Bog"}, {"definitionId": "Plain Bog"}]);
    position["players"][0]["library"] = library;
    let places = ["bf:me:Plain Bog", "tapped:me:Plain Bog", "lands:me"];
    let (engine, net) = ends(&table, &position, "Plain Search", 0, &places);
    // (the Engine also lets a player find nothing)
    let found = ["bf:me:Plain Bog=0", "tapped:me:Plain Bog=1", "lands:me=1"];
    assert_eq!(net, BTreeSet::from([found.map(str::to_string).to_vec()]));
    assert!(net.is_subset(&engine), "{engine:?}");
}

/// CR 714.3, 714.4: a Saga without chapters gets no lore counter and is not sacrificed; it goes on where it was once the
/// static is gone.
#[test]
fn a_saga_without_its_chapters_waits() {
    let table = table();
    let saga = |lore: u32| {
        let counters = if lore == 0 {
            json!({})
        } else {
            json!({"lore": lore})
        };
        at(SAGA.0, json!({"localId": "saga", "counters": counters}))
    };
    for (name, lands) in [("Plain Balm", 1), ("Plain Fade", 0)] {
        let scene = Scene {
            pool: &["W"],
            hand: &["Plain Balm", "Plain Fade"],
            mine: vec![saga(3)],
            foes: board(&["Blood Moon"]),
            ..Scene::default()
        };
        let (engine, net) = ends(&table, &scene.position(), name, 0, &["lands:me", "gy:me"]);
        assert_eq!(net, engine, "{name}");
        let left = format!("lands:me={lands}");
        assert!(engine.iter().all(|end| end.contains(&left)), "{engine:?}");
    }
    let places = [1, 2, 3].map(|n| sym!("lore:me:Urza's Saga:{n}"));
    for moon in [&[][..], &MOONS[..1], &MOONS[1..2], &MOONS[2..]] {
        for lore in 0..3 {
            let scene = Scene {
                step: "draw",
                hand: &["Plain Balm"],
                mine: vec![saga(lore), at("Forest", json!({}))],
                foes: board(moon),
                pool: &["W"],
                ..Scene::default()
            };
            let mut start = None;
            let (state, _) = table.play(&scene.position(), |state, request| {
                let main = format!("{:?}", state.step) == "PrecombatMain";
                if !main && start.is_none() {
                    start = Some(table.marking(state, "me"));
                }
                (!main).then(|| idle(request))
            });
            let ended = table.marking(&state, "me");
            let net = table.net();
            let pass = net.transitions.need("pass:me:draw".into());
            let passed = net.fire(&start.expect("the draw step"), &pass);
            let count = |m: &Marking| places.map(|p| m.of(&p));
            assert_eq!(count(&passed), count(&ended), "{lore} beside {moon:?}");
            let total: f64 = count(&ended).iter().sum();
            let more = if moon.is_empty() { lore + 1 } else { lore };
            assert_eq!(total, f64::from(more.min(1)), "{lore} beside {moon:?}");
        }
    }
}
