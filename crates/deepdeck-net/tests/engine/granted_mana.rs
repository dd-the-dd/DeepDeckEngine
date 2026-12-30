//! A mana ability a static ability gives to permanents: what the Engine lets me cast with the mana of my permanents is what
//! the net does, from the same position. Every spell of these hands has a colour that nothing but the given ability makes.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const DRONE: Printed = ("Plain Drone", "Creature — Eldrazi Drone", "{3}", "2/2", "");
/// One instant per colour, and one that asks for two blue mana.
pub(super) const RAYS: [Printed; 5] = [
    ("White Ray", "Instant", "{W}", "", "You gain 1 life."),
    ("Blue Ray", "Instant", "{U}", "", "You gain 1 life."),
    ("Black Ray", "Instant", "{B}", "", "You gain 1 life."),
    ("Red Ray", "Instant", "{R}", "", "You gain 1 life."),
    ("Green Ray", "Instant", "{G}", "", "You gain 1 life."),
];
const TWIN: Printed = ("Twin Ray", "Instant", "{U}{U}", "", "You gain 2 life.");
const WRECK: Printed = ("Wreck", "Instant", "{G}", "", "Destroy target artifact.");

const LANTERN: Printed = (
    "Chromatic Lantern",
    "Artifact",
    "{3}",
    "",
    "Lands you control have \"{T}: Add one mana of any color.\"\n{T}: Add one mana of any color.",
);
const RITE: Printed = (
    "Cryptolith Rite",
    "Enchantment",
    "{1}{G}",
    "",
    "Creatures you control have \"{T}: Add one mana of any color.\"",
);
const VITALITY: Printed = (
    "Enduring Vitality",
    "Enchantment Creature — Elk Glimmer",
    "{1}{G}{G}",
    "3/3",
    "Vigilance\nCreatures you control have \"{T}: Add one mana of any color.\"\nWhen Enduring Vitality dies, if it was a creature, return it to the battlefield under its owner's control. It's an enchantment. (It's not a creature.)",
);
const TREE: Printed = (
    "The World Tree",
    "Land",
    "",
    "",
    "This land enters tapped.\n{T}: Add {G}.\nAs long as you control six or more lands, lands you control have \"{T}: Add one mana of any color.\"",
);
const PATH: Printed = (
    "Path of Annihilation",
    "Enchantment",
    "{3}{G}",
    "",
    "Devoid (This card has no color.)\nWhen this enchantment enters, create two 0/1 colorless Eldrazi Spawn creature tokens with \"Sacrifice this token: Add {C}.\"\nEldrazi you control have \"{T}: Add one mana of any color.\"\nWhenever you cast a creature spell with mana value 7 or greater, you gain 4 life.",
);
const PARADE: Printed = (
    "Springleaf Parade",
    "Enchantment",
    "{X}{G}{G}",
    "",
    "When this enchantment enters, create X 1/1 colorless Shapeshifter creature tokens with changeling. (They're every creature type.)\nCreature tokens you control have \"{T}: Add one mana of any color.\"",
);
const PORTAL: Printed = (
    "Riftstone Portal",
    "Land",
    "",
    "",
    "{T}: Add {C}.\nAs long as this card is in your graveyard, lands you control have \"{T}: Add {G} or {W}.\"",
);
const CHANNELERS: Printed = (
    "Mul Daya Channelers",
    "Creature — Elf Druid Shaman",
    "{1}{G}{G}",
    "2/2",
    "Play with the top card of your library revealed.\nAs long as the top card of your library is a creature card, this creature gets +3/+3.\nAs long as the top card of your library is a land card, this creature has \"{T}: Add two mana of any one color.\"",
);
const GIVEN: &str = "modifier:grantActivatedAbility";

/// The card, once sure that each line of it is a rule and that one gives a mana ability: a line the parser refuses would
/// leave no trace in the comparison.
fn read(card: Printed) -> Printed {
    let json = serde_json::to_value(compiled(card)).expect("a definition");
    let rules = json["rules"].as_array().expect("rules");
    assert_eq!(
        rules.len(),
        card.4.lines().count(),
        "{}: {rules:#?}",
        card.0
    );
    let gives = rules
        .iter()
        .filter_map(|rule| rule["modifiers"].as_array())
        .flatten()
        .filter(|m| m["kind"] == "grantActivatedAbility" && m["ability"]["kind"] == "manaAbility");
    assert_eq!(gives.count(), 1, "{}", card.0);
    card
}

/// The table where I play this card, and the other player too.
fn table(giver: Printed) -> Table {
    let cards = [read(giver), BEAR, DRONE, TWIN, WRECK, FOREST];
    let mut deck: Vec<Printed> = cards.iter().chain(&RAYS).flat_map(|c| [*c; 6]).collect();
    deck.extend([SWAMP; 12]);
    let table = Table::new(&deck, &deck);
    assert!(!said(&table), "{}: {:?}", giver.0, table.net.unclassified);
    table
}
/// Does the net say that it does not play a given ability?
fn said(table: &Table) -> bool {
    table
        .net
        .unclassified
        .keys()
        .any(|key| key.starts_with(GIVEN))
}

/// My main phase with these permanents, these cards in my hand and my graveyard; the other player's permanents.
pub fn main_phase(mine: Vec<Value>, foes: Vec<Value>, hand: &[&str], graveyard: &[&str]) -> Value {
    let named = |cards: &[&str]| -> Vec<Value> {
        cards.iter().map(|c| json!({"definitionId": c})).collect()
    };
    let library = vec![json!({"definitionId": "Swamp"}); 6];
    json!({
        "turnNumber": 3, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(hand), "graveyard": named(graveyard),
             "battlefield": mine, "library": library},
            {"playerId": "opponent", "life": 20, "battlefield": foes, "library": library},
        ]
    })
}
fn one(name: &str) -> Value {
    at(name, json!({"localId": format!("a {name}")}))
}
/// `n` of them, tapped.
fn tapped(name: &str, n: usize) -> impl Iterator<Item = Value> {
    (0..n).map(move |i| {
        at(
            name,
            json!({"localId": format!("{name} {i}"), "tapped": true}),
        )
    })
}
fn arrived(name: &str) -> Value {
    at(
        name,
        json!({"localId": format!("new {name}"), "enteredThisTurn": true}),
    )
}
fn rays() -> Vec<&'static str> {
    RAYS.iter().chain([&TWIN]).map(|c| c.0).collect()
}

/// What the net lets me cast once I made any of the mana my permanents make.
pub fn paid(net: &Live, marking: &Marking) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![net.settle(marking)];
    let mut seen = BTreeSet::new();
    while let Some(marking) = waiting.pop() {
        found.extend(allowed_now(net, &marking));
        for t in net.enabled_transitions(&marking) {
            if t.is("mana") && t.side == Some("me".into()) {
                let after = net.fire(&marking, &t);
                if seen.insert(format!("{:?}", deepdeck_net::marking::marking_key(&after))) {
                    waiting.push(after);
                }
            }
        }
    }
    found
}
fn mine(request: &EngineDecisionRequest) -> bool {
    request.player_id == "me" && request.kind == DecisionKind::Priority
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
/// The names without "cast ", joined.
pub(super) fn shown(moves: &BTreeSet<String>) -> String {
    let names: Vec<&str> = moves
        .iter()
        .map(|m| m.trim_start_matches("cast "))
        .collect();
    names.join(", ")
}
/// What I may cast at my first priority, the same in the Engine and in the net.
pub fn cast(table: &Table, position: &Value) -> String {
    let asked = table.try_turns(position, 1, |_, request| {
        (!mine(request)).then(|| idle(request))
    });
    // the Engine does not ask a player who can do nothing: the list is empty then
    let (state, engine) = match asked.filter(|(_, request)| mine(request)) {
        Some((state, request)) => {
            let engine = offered(&state, &request);
            (state, engine)
        }
        None => (table.placed(position), BTreeSet::new()),
    };
    let net = table.whole(|| paid(table.net(), &table.marking(&state, "me")));
    assert_eq!(net, engine);
    shown(&engine)
}

const ANY: &str = "Black Ray, Blue Ray, Green Ray, Red Ray, White Ray";

#[test]
fn a_land_makes_any_colour_beside_the_lantern() {
    let table = table(LANTERN);
    let with =
        |mine: Vec<Value>, foes: Vec<Value>| cast(&table, &main_phase(mine, foes, &rays(), &[]));
    // (the Lantern is tapped: the Forest alone makes the mana, and one mana)
    let lantern = || tapped("Chromatic Lantern", 1);
    let mine = lantern().chain([one("Forest")]).collect();
    assert_eq!(with(mine, vec![]), ANY);
    assert_eq!(with(vec![one("Forest")], vec![]), "Green Ray");
    // another player's gives my lands nothing
    assert_eq!(with(vec![one("Forest")], lantern().collect()), "Green Ray");
    // a creature is no land
    let mine = lantern().chain([one("Grizzly Bears")]).collect();
    assert_eq!(with(mine, vec![]), "");
}

#[test]
fn a_ready_creature_makes_mana_once_beside_the_rite() {
    let table = table(RITE);
    let with = |creatures: Vec<Value>| {
        let mine = creatures
            .into_iter()
            .chain([one("Cryptolith Rite")])
            .collect();
        cast(&table, &main_phase(mine, vec![], &rays(), &[]))
    };
    assert_eq!(with(vec![one("Grizzly Bears")]), ANY); // (not Twin Ray)
    // CR 302.6
    assert_eq!(with(vec![arrived("Grizzly Bears")]), "");
    assert_eq!(with(tapped("Grizzly Bears", 1).collect()), "");
    let both = with(vec![one("Grizzly Bears"), one("Plain Drone")]);
    assert_eq!(
        both,
        "Black Ray, Blue Ray, Green Ray, Red Ray, Twin Ray, White Ray"
    );
    // two of the cards that give it: one tap is still one mana
    let twice = with(vec![
        one("Grizzly Bears"),
        at("Cryptolith Rite", json!({"localId": "another Rite"})),
    ]);
    assert_eq!(twice, ANY);
}

#[test]
fn a_creature_gives_the_ability_to_itself_too() {
    let table = table(VITALITY);
    let with = |mine: Vec<Value>| cast(&table, &main_phase(mine, vec![], &rays(), &[]));
    assert_eq!(with(vec![one("Enduring Vitality")]), ANY);
    assert_eq!(with(vec![arrived("Enduring Vitality")]), "");
    // tapped or just arrived, it gives it to the others
    let others = vec![arrived("Enduring Vitality"), one("Grizzly Bears")];
    assert_eq!(with(others), ANY);
}

#[test]
fn the_ability_comes_with_the_sixth_land() {
    let table = table(TREE);
    let with = |down: usize, ready: &str| {
        let mine = tapped("Forest", down)
            .chain([one(ready), at("The World Tree", json!({"tapped": true}))])
            .collect();
        cast(&table, &main_phase(mine, vec![], &rays(), &[]))
    };
    assert_eq!(with(3, "Forest"), "Green Ray");
    assert_eq!(with(4, "Forest"), ANY);
    // a creature is not given it
    assert_eq!(with(5, "Grizzly Bears"), "");
    // the land that gives it has it
    let itself = |down: usize| {
        let mine = tapped("Forest", down)
            .chain([one("The World Tree")])
            .collect();
        cast(&table, &main_phase(mine, vec![], &rays(), &[]))
    };
    assert_eq!(itself(4), "Green Ray");
    assert_eq!(itself(5), ANY);
}

#[test]
fn the_ability_goes_to_the_creatures_of_a_type() {
    let table = table(PATH);
    let with = |creature: &str| {
        let mine = vec![one("Path of Annihilation"), one(creature)];
        cast(&table, &main_phase(mine, vec![], &rays(), &[]))
    };
    assert_eq!(with("Plain Drone"), ANY);
    assert_eq!(with("Grizzly Bears"), "");
}

#[test]
fn the_ability_goes_to_the_tokens_only() {
    let table = table(PARADE);
    let given: BTreeSet<Sym> = table
        .net
        .transitions
        .all()
        .iter()
        .filter(|t| t.told("manaGiven").truthy() && t.side == Some("me".into()))
        .filter_map(|t| t.card)
        .collect();
    assert!(!given.is_empty());
    for card in given {
        let info = table.net.kinds.get(&("me".into(), card));
        assert!(info.is_some_and(|info| info.token), "{card}");
    }
}

#[test]
fn the_ability_goes_with_the_card_that_gives_it() {
    let table = table(LANTERN);
    let board = vec![
        one("Chromatic Lantern"),
        one("Forest"),
        at("Forest", json!({"localId": "another Forest"})),
    ];
    let hand = ["Wreck", "Blue Ray", "Green Ray"];
    let position = main_phase(board, vec![], &hand, &[]);
    assert_eq!(cast(&table, &position), "Blue Ray, Green Ray, Wreck");
    let mut played = false;
    let (state, request) = table.play(&position, |state, request| {
        if !mine_first(request, &mut played) {
            return (!mine(request) || !state.stack.is_empty()).then(|| idle(request));
        }
        let wreck = request.options.iter().position(|o| {
            o.kind == ActionKind::CastSpell
                && o.card_instance_id
                    .as_ref()
                    .is_some_and(|id| name_of(state, id) == "Wreck")
        });
        Some(wreck.expect("it may be cast"))
    });
    let engine = offered(&state, &request);
    let net = table.whole(|| paid(table.net(), &table.marking(&state, "me")));
    assert_eq!(net, engine);
    assert_eq!(shown(&engine), "Green Ray");
}
/// Is this my first priority? (once)
fn mine_first(request: &EngineDecisionRequest, played: &mut bool) -> bool {
    let first = mine(request) && !*played;
    *played |= first;
    first
}

#[test]
fn a_card_gives_the_ability_from_the_graveyard() {
    // CR 113.6b: from there only
    let table = table(PORTAL);
    let buried = main_phase(vec![one("Swamp")], vec![], &rays(), &["Riftstone Portal"]);
    assert_eq!(cast(&table, &buried), "Black Ray, Green Ray, White Ray");
    let there = vec![one("Swamp"), one("Riftstone Portal")];
    let there = main_phase(there, vec![], &rays(), &[]);
    assert_eq!(cast(&table, &there), "Black Ray");
}

#[test]
fn one_choice_whatever_gives_the_ability() {
    let mut deck = [RITE, VITALITY, BEAR, FOREST].map(|c| [c; 4]).concat();
    deck.extend([SWAMP; 12]);
    let table = Table::new(&deck, &[SWAMP; 24]);
    let there = |givers: &[&str]| {
        let mine = givers.iter().chain(&["Grizzly Bears"]).map(|n| one(n));
        let state = table.placed(&main_phase(mine.collect(), vec![], &[], &[]));
        let marking = table.net.settle(&table.marking(&state, "me"));
        let moves = table.net.enabled_transitions(&marking).into_iter();
        moves
            .filter(|t| t.is("mana") && t.takes("bf:me:Grizzly Bears".into()))
            .count()
    };
    assert_eq!(there(&[]), 0);
    for givers in [
        &["Cryptolith Rite"][..],
        &["Enduring Vitality"],
        &["Cryptolith Rite", "Enduring Vitality"],
    ] {
        assert_eq!(there(givers), 5, "{givers:?}");
    }
}

#[test]
fn a_condition_the_net_does_not_read_is_said() {
    let deck = [read(CHANNELERS), FOREST].map(|c| [c; 12]).concat();
    let table = Table::new(&deck, &[SWAMP; 24]);
    assert!(said(&table));
    let mut given = table.net.transitions.all().into_iter();
    assert!(!given.any(|t| t.told("manaGiven").truthy()));
}

/// "Nonbasic lands are Mountains" (CR 305.7): they lose what they do and tap for {R}; what another permanent gives them
/// stays, but for a land that has become one too.
#[test]
fn nonbasic_lands_of_one_type() {
    let moon: Printed = (
        "Blood Moon",
        "Enchantment",
        "{2}{R}",
        "",
        "Nonbasic lands are Mountains.",
    );
    let harbinger: Printed = (
        "Harbinger of the Seas",
        "Creature — Merfolk Wizard",
        "{1}{U}{U}",
        "2/2",
        "Nonbasic lands are Islands.",
    );
    let grove: Printed = (
        "Lonely Grove",
        "Land",
        "",
        "",
        "{T}: Add {G}.\n{1}, {T}: You gain 1 life.",
    );
    let dual: Printed = ("Plain Dual", "Land — Forest Island", "", "", "");
    let tomb: Printed = (
        "Urborg, Tomb of Yawgmoth",
        "Legendary Land",
        "",
        "",
        "Each land is a Swamp in addition to its other land types.",
    );
    let cards = [
        moon, harbinger, grove, dual, tomb, LANTERN, BEAR, TWIN, FOREST,
    ];
    let mut deck: Vec<Printed> = cards.iter().chain(&RAYS).flat_map(|c| [*c; 4]).collect();
    deck.extend([SWAMP; 12]);
    let table = Table::new(&deck, &deck);
    let with = |mine: &[&str], foes: &[&str]| {
        let mine = mine.iter().map(|c| one(c));
        let mine = mine.chain(tapped("Swamp", 1)).collect();
        let foes = foes.iter().map(|c| one(c)).collect();
        cast(&table, &main_phase(mine, foes, &rays(), &[]))
    };
    let (moon, sea) = (["Blood Moon"], ["Harbinger of the Seas"]);
    assert_eq!(with(&["Lonely Grove"], &[]), "Green Ray");
    assert_eq!(with(&["Lonely Grove"], &moon), "Red Ray");
    assert_eq!(with(&["Lonely Grove"], &sea), "Blue Ray");
    assert_eq!(with(&["Lonely Grove", "Blood Moon"], &[]), "Red Ray");
    assert_eq!(with(&["Plain Dual"], &[]), "Blue Ray, Green Ray");
    assert_eq!(with(&["Plain Dual"], &moon), "Red Ray");
    assert_eq!(with(&["Forest"], &moon), "Green Ray");
    // its other ability
    let both = ["Lonely Grove", "Forest"];
    assert!(with(&both, &[]).contains("activate Lonely Grove"));
    assert_eq!(with(&both, &moon), "Green Ray, Red Ray");
    // a land that gives the others a type is a Mountain and nothing else
    let swamps = ["Urborg, Tomb of Yawgmoth", "Forest"];
    assert_eq!(with(&swamps, &[]), "Black Ray, Green Ray");
    assert_eq!(with(&swamps, &moon), "Green Ray, Red Ray");
    // what an artifact gives them stays
    let mine = tapped("Chromatic Lantern", 1).chain([one("Lonely Grove")]);
    let foes = vec![one("Blood Moon")];
    let position = main_phase(mine.collect(), foes, &rays(), &[]);
    assert_eq!(cast(&table, &position), ANY);
}
