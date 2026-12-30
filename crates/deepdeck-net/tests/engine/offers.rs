//! What a player may cast or activate, once something in the game changes it: the Engine's list and the net's are the same.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const GHOUL: Printed = ("Walking Corpse", "Creature — Zombie", "{1}{B}", "2/2", "");
const GOBLIN: Printed = (
    "Raging Goblin",
    "Creature — Goblin Berserker",
    "{R}",
    "1/1",
    "Haste",
);
const OGRE: Printed = ("Gray Ogre", "Creature — Ogre", "{2}{R}", "2/2", "");
const RING: Printed = (
    "Tormod's Crypt",
    "Artifact",
    "{0}",
    "",
    "{T}, Sacrifice this artifact: Exile target player's graveyard.",
);
const MOTHER: Printed = (
    "Mother of Runes",
    "Creature — Human Cleric",
    "{W}",
    "1/1",
    "{T}: Target creature you control gains protection from the color of your choice until end of turn.",
);

/// My first main phase, with this pool, hand, graveyard and battlefield; the other player's battlefield.
#[derive(Default)]
struct Scene<'a> {
    pool: &'a [&'a str],
    hand: &'a [&'a str],
    graveyard: &'a [&'a str],
    mine: Vec<Value>,
    foes: Vec<Value>,
}
impl Scene<'_> {
    fn position(&self) -> Value {
        let named = |cards: &[&str]| -> Vec<Value> {
            cards.iter().map(|c| json!({"definitionId": c})).collect()
        };
        let library = vec![json!({"definitionId": "Swamp"}); 15];
        json!({
            "turnNumber": 3,
            "activePlayerId": "me",
            "step": "precombatMain",
            "players": [
                {"playerId": "me", "life": 20, "manaPool": self.pool, "hand": named(self.hand),
                 "graveyard": named(self.graveyard), "battlefield": self.mine, "library": library},
                {"playerId": "opponent", "life": 20, "battlefield": self.foes, "library": library},
            ]
        })
    }
}

fn deck(cards: &[Printed]) -> Vec<Printed> {
    let mut deck: Vec<Printed> = cards.iter().flat_map(|c| [*c; 4]).collect();
    deck.extend([SWAMP; 24]);
    deck
}

fn idle(request: &EngineDecisionRequest) -> usize {
    let quiet = [
        ActionKind::PassPriority,
        ActionKind::FinishAttackers,
        ActionKind::FinishBlockers,
    ];
    let found = request.options.iter().position(|o| quiet.contains(&o.kind));
    found.unwrap_or(0)
}

/// The two lists of my moves at my first priority of this scene, the same, and what they are.
fn same(table: &Table, scene: &Scene) -> BTreeSet<String> {
    let mine = |request: &EngineDecisionRequest| {
        request.player_id == "me" && request.kind == DecisionKind::Priority
    };
    let asked = table.try_turns(&scene.position(), 1, |_, request| {
        (!mine(request)).then(|| idle(request))
    });
    // the Engine does not ask a player who can do nothing: the list is empty then
    let (state, engine) = match asked.filter(|(_, request)| mine(request)) {
        Some((state, request)) => {
            let engine = offered(&state, &request);
            (state, engine)
        }
        None => (table.placed(&scene.position()), BTreeSet::new()),
    };
    let net = allowed(&table.net, &table.marking(&state, "me"));
    assert_eq!(net, engine);
    engine
}
fn has(moves: &BTreeSet<String>, one: &str) -> bool {
    moves.contains(one)
}

#[test]
fn an_artifact_ban_under_a_static_that_makes_artifacts() {
    let rod: Printed = (
        "Null Rod",
        "Artifact",
        "{2}",
        "",
        "Activated abilities of artifacts can't be activated.",
    );
    let lattice: Printed = (
        "Mycosynth Lattice",
        "Artifact",
        "{6}",
        "",
        "All permanents are artifacts in addition to their other types.\nAll cards that aren't on the battlefield, spells, and permanents are colorless.\nPlayers may spend mana as though it were mana of any color.",
    );
    let table = Table::new(&deck(&[RING, MOTHER, rod, lattice]), &deck(&[rod, lattice]));
    for (rods, lattices) in [(0, 0), (0, 1), (1, 0), (1, 1), (0, 2), (1, 2)] {
        let copies = |name: &str, n: usize| -> Vec<Value> {
            (0..n)
                .map(|k| at(name, json!({"localId": format!("{name} {k}")})))
                .collect()
        };
        let mut foes = copies("Null Rod", rods);
        foes.extend(copies("Mycosynth Lattice", lattices));
        let scene = Scene {
            mine: vec![
                at("Tormod's Crypt", json!({})),
                at("Mother of Runes", json!({})),
            ],
            foes,
            ..Scene::default()
        };
        let moves = same(&table, &scene);
        assert_eq!(has(&moves, "activate Tormod's Crypt"), rods == 0);
        assert_eq!(
            has(&moves, "activate Mother of Runes"),
            rods == 0 || lattices == 0
        );
    }
}

/// "Creatures lose all abilities": what they could activate is gone, for mana too, and nothing else.
#[test]
fn creatures_without_abilities_activate_nothing() {
    let dress: Printed = (
        "Dress Down",
        "Enchantment",
        "{1}{U}",
        "",
        "Flash\nWhen this enchantment enters, draw a card.\nCreatures lose all abilities.\nAt the beginning of the end step, sacrifice this enchantment.",
    );
    let elves: Printed = (
        "Llanowar Elves",
        "Creature — Elf Druid",
        "{G}",
        "1/1",
        "{T}: Add {G}.",
    );
    let table = Table::new(&deck(&[RING, MOTHER, elves, dress]), &deck(&[dress]));
    for foes in [vec![], vec![at("Dress Down", json!({}))]] {
        let there = !foes.is_empty();
        let names = ["Tormod's Crypt", "Mother of Runes", "Llanowar Elves"];
        let scene = Scene {
            mine: names.map(|name| at(name, json!({}))).to_vec(),
            foes,
            ..Scene::default()
        };
        let moves = same(&table, &scene);
        assert!(has(&moves, "activate Tormod's Crypt"));
        assert_eq!(has(&moves, "activate Mother of Runes"), !there);
        // what may give mana, asked of both
        let mut given = None;
        let (state, _) = table.play(&scene.position(), |state, request| {
            let taps = request.options.iter().any(|o| {
                o.decisions.get("manaAbility") == Some(&json!(true))
                    && o.card_instance_id
                        .as_ref()
                        .is_some_and(|id| name_of(state, id) == "Llanowar Elves")
            });
            given = Some(taps);
            None
        });
        let marking = table.marking(&state, "me");
        let moves = table.net.enabled_transitions(&marking);
        let net = moves
            .iter()
            .any(|t| t.is("mana") && t.card == Some("Llanowar Elves".into()));
        assert_eq!((net, given), (!there, Some(!there)));
    }
}

#[test]
fn a_spell_whose_x_is_the_mana_value_exiled_for_it() {
    let shoal: Printed = (
        "Blazing Shoal",
        "Instant — Arcane",
        "{X}{R}{R}",
        "",
        "You may exile a red card with mana value X from your hand rather than pay this spell's mana cost.\nTarget creature gets +X/+0 until end of turn.",
    );
    let table = Table::new(&deck(&[shoal, OGRE, GOBLIN, BEARS]), &[SWAMP; 24]);
    let scene = |hand: &'static [&'static str]| Scene {
        hand,
        mine: vec![at("Grizzly Bears", json!({}))],
        ..Scene::default()
    };
    assert!(!has(
        &same(&table, &scene(&["Blazing Shoal", "Grizzly Bears"])),
        "cast Blazing Shoal"
    ));
    let given = scene(&[
        "Blazing Shoal",
        "Gray Ogre",
        "Raging Goblin",
        "Grizzly Bears",
    ]);
    assert!(has(&same(&table, &given), "cast Blazing Shoal"));
    let (state, _) = table.play(&given.position(), |_, _| None);
    let marking = table.marking(&state, "me");
    let mut found = BTreeSet::new();
    for t in table.net.enabled_transitions(&marking) {
        if t.is("cast") && t.card == Some("Blazing Shoal".into()) {
            found.insert((t.told("pitches").text().to_owned(), t.told("x").py_str()));
        }
    }
    let expected = [("Gray Ogre", "3"), ("Raging Goblin", "1")];
    assert_eq!(
        found,
        expected.map(|(c, x)| (c.to_owned(), x.to_owned())).into()
    );
}

#[test]
fn a_spectacle_cost_asks_the_life_an_opponent_lost() {
    let skewer: Printed = (
        "Skewer the Critics",
        "Sorcery",
        "{2}{R}",
        "",
        "Spectacle {R} (You may cast this spell for its spectacle cost rather than its mana cost if an opponent lost life this turn.)\nSkewer the Critics deals 3 damage to any target.",
    );
    let bolt: Printed = (
        "Lightning Bolt",
        "Instant",
        "{R}",
        "",
        "Lightning Bolt deals 3 damage to any target.",
    );
    let lash: Printed = (
        "Sovereign's Bite",
        "Sorcery",
        "{1}{B}",
        "",
        "Target player loses 3 life and you gain 3 life.",
    );
    let table = Table::new(&deck(&[skewer, lash, BEARS]), &deck(&[bolt, BEARS]));
    let scene = Scene {
        pool: &["B", "B", "R"],
        hand: &["Sovereign's Bite", "Skewer the Critics"],
        foes: vec![at("Grizzly Bears", json!({}))],
        ..Scene::default()
    };
    // three mana: its own cost, whoever lost life
    assert!(has(&same(&table, &scene), "cast Skewer the Critics"));
    let poor = Scene {
        pool: &["R"],
        ..scene
    };
    assert!(!has(&same(&table, &poor), "cast Skewer the Critics"));
    let rich = Scene {
        pool: &["B", "B", "R"],
        ..poor
    };
    let mut cast = false;
    let (state, request) = table.play(&rich.position(), |state, request| {
        let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
        if mine && !cast {
            cast = true;
            return request.options.iter().position(|o| {
                o.kind == ActionKind::CastSpell
                    && o.targets.values().any(
                        |t| matches!(t, TargetRef::Player { player_id } if player_id == "opponent"),
                    )
                    && o.card_instance_id
                        .as_ref()
                        .is_some_and(|id| name_of(state, id) == "Sovereign's Bite")
            });
        }
        (!mine || !state.stack.is_empty()).then(|| idle(request))
    });
    let engine = offered(&state, &request);
    assert!(has(&engine, "cast Skewer the Critics"));
    assert_eq!(allowed(&table.net, &table.marking(&state, "me")), engine);
}

#[test]
fn a_storm_mill_moves_the_cards_of_its_copies() {
    let freeze: Printed = (
        "Brain Freeze",
        "Instant",
        "{1}{U}",
        "",
        "Target player mills three cards.\nStorm (When you cast this spell, copy it for each spell cast before it this turn. You may choose new targets for the copies.)",
    );
    let table = Table::new(&deck(&[freeze]), &[SWAMP; 24]);
    let scene = Scene {
        pool: &["U", "U"],
        hand: &["Brain Freeze"],
        ..Scene::default()
    };
    let (state, _) = table.play(&scene.position(), |_, _| None);
    for storm in [0.0, 2.0, 4.0] {
        let mut marking = table.marking(&state, "me");
        marking.set("storm:me".into(), storm);
        let library: f64 = marking.at("lib:opponent".into());
        let moves = table.net.enabled_transitions(&marking);
        let mills = moves
            .iter()
            .filter(|t| t.is("cast") && t.outputs.iter().any(|(p, _)| *p == "gy:opponent"));
        let mut tried = 0;
        for t in mills {
            let after = table.net.settle(&table.net.fire(&marking, t));
            let gone = (3.0 * (storm + 1.0)).min(library);
            assert_eq!(after.at("lib:opponent".into()), library - gone, "{}", t.id);
            assert_eq!(after.at("gy:opponent".into()), gone, "{}", t.id);
            tried += 1;
        }
        assert!(tried > 0);
    }
}

#[test]
fn a_card_that_may_be_cast_from_the_graveyard_itself() {
    let crawler: Printed = (
        "Gravecrawler",
        "Creature — Zombie",
        "{B}",
        "2/1",
        "This creature can't block.\nYou may cast this card from your graveyard as long as you control a Zombie.",
    );
    let hogaak: Printed = (
        "Hogaak, Arisen Necropolis",
        "Legendary Creature — Avatar",
        "{5}{B/G}{B/G}",
        "8/8",
        "You can't spend mana to cast this spell.\nConvoke, delve (Each creature you tap while casting this spell pays for {1} or one mana of that creature's color. Each card you exile from your graveyard pays for {1}.)\nYou may cast this card from your graveyard.\nTrample",
    );
    let table = Table::new(&deck(&[crawler, hogaak, GHOUL, BEARS]), &[SWAMP; 24]);
    let creatures = |names: &[&str]| -> Vec<Value> {
        let each = names.iter().enumerate();
        each.map(|(n, name)| at(name, json!({"localId": format!("creature {n}")})))
            .collect()
    };
    for (board, may) in [
        (vec![], false),
        (vec!["Grizzly Bears"], false),
        (vec!["Walking Corpse"], true),
    ] {
        let scene = Scene {
            pool: &["B"],
            graveyard: &["Gravecrawler"],
            mine: creatures(&board),
            ..Scene::default()
        };
        assert_eq!(
            has(&same(&table, &scene), "cast Gravecrawler"),
            may,
            "{board:?}"
        );
    }
    let six = [
        "Hogaak, Arisen Necropolis",
        "Swamp",
        "Swamp",
        "Swamp",
        "Swamp",
        "Swamp",
    ];
    for (graveyard, may) in [(&six[..], true), (&six[..5], false)] {
        let scene = Scene {
            graveyard,
            mine: creatures(&["Walking Corpse", "Walking Corpse"]),
            ..Scene::default()
        };
        assert_eq!(
            has(&same(&table, &scene), "cast Hogaak, Arisen Necropolis"),
            may,
            "{graveyard:?}"
        );
    }
}
