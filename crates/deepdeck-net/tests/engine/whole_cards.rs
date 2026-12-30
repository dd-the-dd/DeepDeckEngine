//! Cards with their whole text: what one play of each gives in the Engine and in the net, whatever is chosen, and what the
//! net says it does not do of them.

use super::compact::{GIVER, OGRE};
use super::lasting::{Scene, deck, has, idle, same, same_after};
use super::unread::tells;
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const WHISPER: Printed = (
    "Night's Whisper",
    "Sorcery",
    "{1}{B}",
    "",
    "You draw two cards and you lose 2 life.",
);
const UNAGI: Printed = (
    "The Unagi of Kyoshi Island",
    "Legendary Creature — Serpent",
    "{3}{U}{U}",
    "5/5",
    "Flash\nWard—Waterbend {4}. (Whenever this creature becomes the target of a spell or ability an opponent controls, counter it unless that player pays {4}. They can tap their artifacts and creatures to help. Each one pays for {1}.)\nWhenever an opponent draws their second card each turn, you draw two cards.",
);
const FIREPOWER: Printed = (
    "Fated Firepower",
    "Enchantment",
    "{X}{R}{R}{R}",
    "",
    "Flash\nThis enchantment enters with X fire counters on it.\nIf a source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus an amount of damage equal to the number of fire counters on this enchantment instead.",
);
const VISTA: Printed = (
    "Tarnation Vista",
    "Land",
    "",
    "",
    "This land enters tapped. As it enters, choose a color.\n{T}: Add one mana of the chosen color.\n{1}, {T}: For each color among monocolored permanents you control, add one mana of that color.",
);
const MAGETA: Printed = (
    "Mageta the Lion",
    "Legendary Creature — Human Spellshaper",
    "{3}{W}{W}",
    "3/3",
    "{2}{W}{W}, {T}, Discard two cards: Destroy all creatures except for Mageta. Those creatures can't be regenerated.",
);
const REINCARNATION: Printed = (
    "Reincarnation",
    "Instant",
    "{1}{G}{G}",
    "",
    "Choose target creature. When that creature dies this turn, return a creature card from its owner's graveyard to the battlefield under the control of that creature's owner.",
);
const SHERIFF: Printed = (
    "Sheriff of Safe Passage",
    "Creature — Human Knight",
    "{2}{W}",
    "0/0",
    "This creature enters with a +1/+1 counter on it plus an additional +1/+1 counter on it for each other creature you control.\nPlot {1}{W} (You may pay {1}{W} and exile this card from your hand. Cast it as a sorcery on a later turn without paying its mana cost. Plot only as a sorcery.)",
);
const DOUBLE: Printed = (
    "Spark Double",
    "Creature — Illusion",
    "{3}{U}",
    "0/0",
    "You may have this creature enter as a copy of a creature or planeswalker you control, except it enters with an additional +1/+1 counter on it if it's a creature, it enters with an additional loyalty counter on it if it's a planeswalker, and it isn't legendary.",
);
const MIRRORLAKE: Printed = (
    "Littjara Mirrorlake",
    "Land",
    "",
    "",
    "This land enters tapped.\n{T}: Add {U}.\n{2}{G}{G}{U}, {T}, Sacrifice this land: Create a token that's a copy of target creature you control, except it enters with an additional +1/+1 counter on it. Activate only as a sorcery.",
);
const REVELATIONS: Printed = (
    "Solstice Revelations",
    "Instant — Lesson",
    "{2}{R}",
    "",
    "Exile cards from the top of your library until you exile a nonland card. You may cast that card without paying its mana cost if the spell's mana value is less than the number of Mountains you control. If you don't cast that card this way, put it into your hand.\nFlashback {6}{R} (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
);

/// What these places hold once I cast or activated `name` (after `before` times where the first choice is made) and all of it
/// resolved: every way the Engine lets me, and every way the net does.
pub fn ends(
    table: &Table,
    position: &Value,
    name: &str,
    before: usize,
    places: &[&str],
) -> (BTreeSet<Vec<String>>, BTreeSet<Vec<String>>) {
    ends_from(table, position, &vec![name; before], name, places)
}
/// `ends`, once each of these was played, one after the other.
pub fn ends_from(
    table: &Table,
    position: &Value,
    setup: &[&str],
    name: &str,
    places: &[&str],
) -> (BTreeSet<Vec<String>>, BTreeSet<Vec<String>>) {
    let before = setup.len();
    let (mut engine, mut start) = (BTreeSet::new(), None);
    let mut scripts: Vec<Vec<usize>> = vec![vec![]];
    let mut games = 0;
    while let Some(script) = scripts.pop() {
        games += 1;
        assert!(games < 500, "{name}: too many choices");
        let mut widths = vec![];
        let mut plays = 0;
        let (state, _) = table.play(position, |state, request| {
            let options: Vec<usize> = if request.kind != DecisionKind::Priority {
                (0..request.options.len()).collect()
            } else if request.player_id != "me" || !state.stack.is_empty() {
                return Some(idle(request));
            } else if plays > before {
                return None;
            } else {
                if plays == before && start.is_none() {
                    start = Some(table.marking(state, "me"));
                }
                let named = setup.get(plays).copied().unwrap_or(name);
                plays += 1;
                let found = request.options.iter().enumerate().filter(|(_, o)| {
                    // (its mana ability is another kind of move; plot is told, not played)
                    let aside = ["manaAbility", "plot"];
                    matches!(
                        o.kind,
                        ActionKind::PlayLand | ActionKind::CastSpell | ActionKind::ActivateAbility
                    ) && !aside
                        .iter()
                        .any(|how| o.decisions.get(*how) == Some(&json!(true)))
                        && o.card_instance_id
                            .as_ref()
                            .is_some_and(|id| name_of(state, id) == named)
                });
                let found: Vec<usize> = found.map(|(i, _)| i).collect();
                assert!(!found.is_empty(), "{named} may not be played");
                found
            };
            if plays <= before {
                return Some(options[0]);
            }
            let chosen = script.get(widths.len()).copied().unwrap_or(0);
            widths.push(options.len());
            Some(options[chosen])
        });
        for (at, width) in widths.iter().enumerate().skip(script.len()) {
            for other in 1..*width {
                let mut next = script.clone();
                next.resize(at, 0);
                next.push(other);
                scripts.push(next);
            }
        }
        engine.insert(held(&table.marking(&state, "me"), places));
    }
    let start = start.expect("my priority");
    let net = table.net();
    let plays = net.enabled_transitions(&start).into_iter();
    let mut waiting: Vec<(Marking, String)> = plays
        .filter(|t| {
            (t.is("cast") || t.is("activate") || t.is("land")) && t.card == Some(name.into())
        })
        .map(|t| (net.resolve_held(&net.fire(&start, &t)), t.id.to_string()))
        .collect();
    let mut found = BTreeSet::new();
    let mut steps = 0;
    while let Some((marking, trail)) = waiting.pop() {
        steps += 1;
        assert!(steps < 5_000, "{name}: the net does not come to an end");
        // (what happens by itself, or is still to choose)
        let left = [
            "cast", "activate", "mana", "land", "attack", "block", "pass",
        ];
        let next = net.enabled_transitions(&marking).into_iter();
        let next: Vec<_> = next
            .filter(|t| !left.iter().any(|kind| t.is(kind)))
            .collect();
        if next.is_empty() {
            let end = held(&marking, places);
            if !engine.contains(&end) {
                eprintln!("DEBUG wrong end {trail} :: {end:?} :: {marking:?}");
            }
            found.insert(end);
        }
        waiting.extend(
            next.iter()
                .map(|t| (net.resolve_held(&net.fire(&marking, t)), format!("{trail} > {}", t.id))),
        );
    }
    (engine, found)
}
/// The same ends, that many.
fn agree(table: &Table, scene: &Scene, name: &str, before: usize, places: &[&str], count: usize) {
    let (engine, net) = ends(table, &scene.position(), name, before, places);
    assert_eq!(net, engine, "{name}");
    assert_eq!(engine.len(), count, "{name}: {engine:?}");
}
fn bears(count: usize) -> Vec<Value> {
    let each = (0..count).map(|n| at(BEARS.0, json!({"localId": format!("bears {n}")})));
    each.collect()
}
/// (with a land: the Engine gives no priority to a player who can do nothing)
fn with_land(mut board: Vec<Value>) -> Vec<Value> {
    board.push(at("Swamp", json!({})));
    board
}
const CREATURES: [&str; 5] = [
    "creatures:me",
    "creatures:opponent",
    "gy:me",
    "gy:opponent",
    "hand:me",
];

#[test]
fn mageta_destroys_every_other_creature() {
    let table = Table::new(&deck(&[MAGETA, BEARS]), &deck(&[BEARS]));
    for others in [2, 0] {
        let mut mine = bears(others);
        mine.push(at(MAGETA.0, json!({"localId": "mageta"})));
        let foe = |n: usize| at(BEARS.0, json!({"localId": format!("foe {n}")}));
        let scene = Scene {
            pool: &["W"; 4],
            hand: &["Swamp", "Swamp"],
            mine: with_land(mine),
            foes: (0..others).map(foe).collect(),
            ..Scene::default()
        };
        agree(&table, &scene, MAGETA.0, 0, &CREATURES, 1);
    }
}

#[test]
fn the_unagi_draws_at_the_second_card_of_an_opponent() {
    let table = Table::new(&deck(&[WHISPER, BEARS]), &deck(&[UNAGI]));
    let scene = Scene {
        pool: &["B"; 4],
        hand: &[WHISPER.0, WHISPER.0],
        mine: with_land(vec![]),
        foes: vec![at(UNAGI.0, json!({}))],
        ..Scene::default()
    };
    let places = ["hand:me", "hand:opponent", "lib:opponent"];
    // the first of my two sorceries draws the second card of the turn, the other one does not
    agree(&table, &scene, WHISPER.0, 0, &places, 1);
    agree(&table, &scene, WHISPER.0, 1, &places, 1);
}
#[test]
fn the_unagi_has_flash_and_a_ward_that_is_said() {
    let table = Table::new(&deck(&[UNAGI]), &deck(&[BEARS]));
    for pool in [&["U"; 5][..], &["U"; 3]] {
        let scene = Scene {
            step: "endStep",
            theirs: true,
            pool,
            hand: &[UNAGI.0],
            mine: with_land(vec![]),
            ..Scene::default()
        };
        let moves = same(&table, &scene);
        assert_eq!(has(&moves, &format!("cast {}", UNAGI.0)), pool.len() == 5);
    }
    tells(UNAGI, "ward:payWaterbend");
}

#[test]
fn sheriff_of_safe_passage_counts_the_other_creatures() {
    let table = Table::new(&deck(&[SHERIFF, BEARS]), &deck(&[BEARS]));
    let places = [
        "creatures:me",
        "perms:me",
        "boost:me:Sheriff of Safe Passage",
        "tough:me:Sheriff of Safe Passage",
    ];
    for others in [0, 2] {
        let scene = Scene {
            pool: &["W"; 3],
            hand: &[SHERIFF.0],
            mine: with_land(bears(others)),
            ..Scene::default()
        };
        agree(&table, &scene, SHERIFF.0, 0, &places, 1);
    }
    tells(SHERIFF, "keyword:plot@rules[1]");
}

#[test]
fn spark_double_copies_a_creature_or_dies() {
    let table = Table::new(&deck(&[DOUBLE, BEARS]), &deck(&[BEARS]));
    let places = ["creatures:me", "perms:me", "gy:me"];
    for (others, ways) in [(1, 2), (0, 1)] {
        let scene = Scene {
            pool: &["U"; 4],
            hand: &[DOUBLE.0],
            mine: with_land(bears(others)),
            ..Scene::default()
        };
        agree(&table, &scene, DOUBLE.0, 0, &places, ways);
    }
    // the counter the copy has, and that it is not legendary
    tells(DOUBLE, "entersAsCopy:counters@rules[0]");
    tells(DOUBLE, "entersAsCopy:removeLegendary@rules[0]");
}

/// A comparison the net is known to lose: what it answers today, to the letter. It fails once the net answers as the Engine
/// (the mark is no longer needed) or otherwise wrong.
fn known_gap(table: &Table, scene: &Scene, name: &str, places: &[&str], today: &[&str]) {
    let (engine, net) = ends(table, &scene.position(), name, 0, places);
    let today: Vec<String> = today.iter().map(|p| (*p).to_owned()).collect();
    assert_ne!(net, engine, "{name}: nothing needs this mark");
    assert_eq!(net, BTreeSet::from([today]), "{name}: another wrong answer");
}

/// KNOWN GAP: the token is a copy of the target (CR 707.2), and the net makes a permanent with no name, not a creature. It says
/// so. The ability is used only with a creature to copy (CR 602.2b).
#[test]
fn littjara_mirrorlake_makes_a_token_of_a_creature() {
    let table = Table::new(&deck(&[MIRRORLAKE, BEARS]), &deck(&[BEARS]));
    let scene = |others: usize, foes: usize| {
        let mut mine = bears(others);
        mine.push(at(MIRRORLAKE.0, json!({"localId": "lake"})));
        let foe = |n: usize| at(BEARS.0, json!({"localId": format!("foe {n}")}));
        Scene {
            pool: &["G", "G", "G", "G", "U"],
            mine: with_land(mine),
            foes: (0..foes).map(foe).collect(),
            ..Scene::default()
        }
    };
    let places = ["creatures:me", "perms:me", "gy:me"];
    let (engine, _) = ends(&table, &scene(1, 0).position(), MIRRORLAKE.0, 0, &places);
    let right = ["creatures:me=2", "perms:me=3", "gy:me=1"].map(str::to_owned);
    assert_eq!(engine, BTreeSet::from([right.to_vec()]));
    let today = ["creatures:me=1", "perms:me=3", "gy:me=1"];
    known_gap(&table, &scene(1, 0), MIRRORLAKE.0, &places, &today);
    tells(MIRRORLAKE, "token:copyOf:chosenTarget@rules[2]");
    // a creature of mine to copy, or it is not activated: the other player's is no target
    let activated = format!("activate {}", MIRRORLAKE.0);
    for (others, foes) in [(1, 0), (2, 1), (0, 0), (0, 1)] {
        let moves = same(&table, &scene(others, foes));
        assert_eq!(has(&moves, &activated), others > 0, "{others} {foes}");
    }
}

const COUNTERPART: Printed = (
    "Cackling Counterpart",
    "Instant",
    "{1}{U}{U}",
    "",
    "Create a token that's a copy of target creature you control.",
);
/// A creature is a target wherever it is in combat, blocked or not, and whatever it was given: one is enough, in both forms of the
/// net. The other player's is none.
#[test]
fn a_copy_needs_one_creature_of_mine_in_any_state() {
    let cast = format!("cast {}", COUNTERPART.0);
    let (bear, ogre) = (BEARS.0, OGRE.0);
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(form, &deck(&[COUNTERPART, GIVER, BEARS]), &deck(&[OGRE]));
        let scene = |step, theirs, mine: Vec<Value>, foes| Scene {
            step,
            theirs,
            pool: &["U", "U", "U"],
            hand: &["Cackling Counterpart"],
            mine: with_land(mine),
            foes,
            ..Scene::default()
        };
        let attacks = |name, foe| at(name, json!({"attacking": foe, "tapped": true}));
        let blocks = |name, foe| at(name, json!({"blocking": foe}));
        let plain = |name| at(name, json!({}));
        for (told, scene) in [
            (
                "at rest",
                scene("precombatMain", false, vec![plain(bear)], vec![]),
            ),
            (
                "attacking",
                scene(
                    "declareAttackers",
                    false,
                    vec![attacks(bear, "opponent")],
                    vec![],
                ),
            ),
            (
                "attacking, blocked",
                scene(
                    "declareBlockers",
                    false,
                    vec![attacks(bear, "opponent")],
                    vec![blocks(ogre, bear)],
                ),
            ),
            (
                "blocking",
                scene(
                    "declareBlockers",
                    true,
                    vec![blocks(bear, ogre)],
                    vec![attacks(ogre, "me")],
                ),
            ),
        ] {
            assert!(has(&same(&table, &scene), &cast), "{form:?}, {told}");
        }
        let none = scene("precombatMain", false, vec![], vec![plain(ogre)]);
        assert!(!has(&same(&table, &none), &cast), "{form:?}, no target");
        // one of my two creatures has been given protection, the other is tapped
        let given = scene(
            "precombatMain",
            false,
            vec![plain(GIVER.0), plain(bear)],
            vec![],
        );
        assert!(has(&same_after(&table, &given, GIVER.0), &cast), "{form:?}");
    }
}

/// "When that creature dies this turn": nothing comes back as the spell resolves, and the net says what it does not do.
#[test]
fn reincarnation_returns_nothing_before_the_creature_dies() {
    let table = Table::new(&deck(&[REINCARNATION, BEARS]), &deck(&[BEARS]));
    let mut position = Scene {
        pool: &["G"; 3],
        hand: &[REINCARNATION.0],
        mine: with_land(bears(1)),
        ..Scene::default()
    }
    .position();
    position["players"][0]["graveyard"] = json!([{"definitionId": BEARS.0}]);
    let (engine, net) = ends(&table, &position, REINCARNATION.0, 0, &CREATURES);
    assert_eq!(net, engine);
    tells(REINCARNATION, "delayed:");
}

/// The damage added, and the mana of a colour chosen or counted, are not played: the net says so.
#[test]
fn what_is_not_played_of_the_others() {
    tells(FIREPOWER, "modifier:replaceDamage@rules[2]");
    tells(VISTA, "addMana:storedColor@rules[1]");
    tells(VISTA, "addMana:eachColorAmongPermanents@rules[2]");
    tells(REVELATIONS, "filter:countPermanents@rules[0]");
}
