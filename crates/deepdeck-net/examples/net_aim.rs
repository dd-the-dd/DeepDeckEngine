//! Temporary, never merged: how much of a net is the copies of an ability for each state of its source, and which of them are
//! the first one with the source renamed. `net_aim <list> <other list> <bare|one>`

use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Sym};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use std::collections::BTreeMap;
use std::time::Instant;

type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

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
/// Four copies of each, `gears` of an Equipment. `told`: an Equipment that gives no keyword gives one, so that its wearer is told
/// apart from the others of its kind.
fn deck(cards: &[Printed], told: bool, gears: usize) -> Vec<Ir> {
    let mut deck = vec![];
    for card in cards {
        let gear = card.1.contains("Equipment");
        if gear && gears == 0 {
            continue;
        }
        let plain = ["Shuko", "Umezawa's Jitte"].contains(&card.0);
        let more = if told && plain {
            "\nEquipped creature has menace."
        } else {
            ""
        };
        deck.extend(vec![read(*card, more); if gear { gears } else { 4 }]);
    }
    deck
}
const GREEN: [Printed; 3] = [
    ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", ""),
    (
        "Llanowar Elves",
        "Creature — Elf Druid",
        "{G}",
        "1/1",
        "{T}: Add {G}.",
    ),
    ("Forest", "Basic Land — Forest", "", "", "({T}: Add {G}.)"),
];

const ELVES: [Printed; 15] = [
    (
        "Llanowar Elves",
        "Creature — Elf Druid",
        "{G}",
        "1/1",
        "{T}: Add {G}.",
    ),
    (
        "Heritage Druid",
        "Creature — Elf Druid",
        "{G}",
        "1/1",
        "Tap three untapped Elves you control: Add {G}{G}{G}.",
    ),
    (
        "Nettle Sentinel",
        "Creature — Elf Warrior",
        "{G}",
        "2/2",
        "This creature doesn't untap during your untap step.\nWhenever you cast a green spell, you may untap this creature.",
    ),
    (
        "Quirion Ranger",
        "Creature — Elf Ranger",
        "{G}",
        "1/1",
        "Return a Forest you control to its owner's hand: Untap target creature. Activate only once each turn.",
    ),
    (
        "Wirewood Symbiote",
        "Creature — Insect",
        "{G}",
        "1/1",
        "Return an Elf you control to its owner's hand: Untap target creature. Activate only once each turn.",
    ),
    (
        "Elvish Visionary",
        "Creature — Elf Shaman",
        "{1}{G}",
        "1/1",
        "When this creature enters, draw a card.",
    ),
    (
        "Priest of Titania",
        "Creature — Elf Druid",
        "{1}{G}",
        "1/1",
        "{T}: Add {G} for each Elf on the battlefield.",
    ),
    (
        "Reclamation Sage",
        "Creature — Elf Shaman",
        "{2}{G}",
        "2/1",
        "When this creature enters, you may destroy target artifact or enchantment.",
    ),
    (
        "Craterhoof Behemoth",
        "Creature — Beast",
        "{5}{G}{G}{G}",
        "5/5",
        "Haste\nWhen this creature enters, creatures you control gain trample and get +X/+X until end of turn, where X is the number of creatures you control.",
    ),
    (
        "Glimpse of Nature",
        "Sorcery",
        "{G}",
        "",
        "Whenever you cast a creature spell this turn, draw a card.",
    ),
    (
        "Green Sun's Zenith",
        "Sorcery",
        "{X}{G}",
        "",
        "Search your library for a green creature card with mana value X or less, put it onto the battlefield, then shuffle. Shuffle Green Sun's Zenith into its owner's library.",
    ),
    (
        "Natural Order",
        "Sorcery",
        "{2}{G}{G}",
        "",
        "As an additional cost to cast this spell, sacrifice a green creature.\nSearch your library for a green creature card, put it onto the battlefield, then shuffle.",
    ),
    (
        "Gaea's Cradle",
        "Legendary Land",
        "",
        "",
        "{T}: Add {G} for each creature you control.",
    ),
    (
        "Dryad Arbor",
        "Land Creature — Forest Dryad",
        "",
        "1/1",
        "(This land isn't a spell, it's affected by summoning sickness, and it has \"{T}: Add {G}.\")",
    ),
    ("Forest", "Basic Land — Forest", "", "", "({T}: Add {G}.)"),
];
const POST: [Printed; 10] = [
    (
        "Cloudpost",
        "Land — Locus",
        "",
        "",
        "This land enters tapped.\n{T}: Add {C} for each Locus on the battlefield.",
    ),
    (
        "Glimmerpost",
        "Land — Locus",
        "",
        "",
        "When this land enters, you gain 1 life for each Locus on the battlefield.\n{T}: Add {C}.",
    ),
    (
        "Karakas",
        "Legendary Land",
        "",
        "",
        "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
    ),
    (
        "Eye of Ugin",
        "Legendary Land",
        "",
        "",
        "Colorless Eldrazi spells you cast cost {2} less to cast.\n{7}, {T}: Search your library for a colorless creature card, reveal it, put it into your hand, then shuffle.",
    ),
    (
        "Primeval Titan",
        "Creature — Giant",
        "{4}{G}{G}",
        "6/6",
        "Trample\nWhenever this creature enters or attacks, you may search your library for up to two land cards, put them onto the battlefield tapped, then shuffle.",
    ),
    (
        "Walking Ballista",
        "Artifact Creature — Construct",
        "{X}{X}",
        "0/0",
        "This creature enters with X +1/+1 counters on it.\n{4}: Put a +1/+1 counter on this creature.\nRemove a +1/+1 counter from this creature: It deals 1 damage to any target.",
    ),
    (
        "Pithing Needle",
        "Artifact",
        "{1}",
        "",
        "As this artifact enters, choose a card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
    ),
    (
        "Expedition Map",
        "Artifact",
        "{1}",
        "",
        "{2}, {T}, Sacrifice this artifact: Search your library for a land card, reveal it, put it into your hand, then shuffle.",
    ),
    (
        "Crop Rotation",
        "Instant",
        "{G}",
        "",
        "As an additional cost to cast this spell, sacrifice a land.\nSearch your library for a land card, put that card onto the battlefield, then shuffle.",
    ),
    ("Forest", "Basic Land — Forest", "", "", "({T}: Add {G}.)"),
];

/// The place of the source's card under its other state: the one the copies are made with.
fn renamed(place: Sym, card: &str, kind: &str) -> Sym {
    let text = place.as_str();
    match text.split_once(':') {
        Some((zone, rest))
            if [
                "bf",
                "tapped",
                "new",
                "atk",
                "blocking",
                "done",
                "struck",
                "blockedKind",
                "boostEot",
                "toughEot",
            ]
            .contains(&zone)
                && rest.split_once(':').is_some_and(|(_, held)| held == card) =>
        {
            Sym::from(format!("{}{kind}", &text[..text.len() - card.len()]))
        }
        _ => place,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mine, theirs, how] = &args[..] else {
        panic!("net_aim <list> <other list> <bare|one>")
    };
    let of = |name: &str| {
        let cards = match name {
            "taxes" => &TAXES[..],
            "breakfast" => &BREAKFAST[..],
            "green" => &GREEN[..],
            "elves" => &ELVES[..],
            "post" => &POST[..],
            _ => panic!("no such list: {name}"),
        };
        deck(cards, false, usize::from(how == "one"))
    };
    let title = format!("{mine} vs {theirs}, {how}");
    let start = Instant::now();
    let net = build_petri_net(&of(mine), &of(theirs), false, 0, None, &Breath::default());
    println!(
        "NET|{title}|moves {}|places {}|kinds {}|ms {}",
        net.transitions.len(),
        net.places.len(),
        net.kinds.len(),
        start.elapsed().as_millis()
    );
    let mut families: BTreeMap<String, usize> = BTreeMap::new();
    let mut kept: BTreeMap<String, usize> = BTreeMap::new();
    let mut told: BTreeMap<&str, usize> = BTreeMap::new();
    let mut shown: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let (mut copies, mut same) = (0usize, 0usize);
    for t in net.transitions.values() {
        let family = t.id.as_str().split(':').next().unwrap_or("").to_owned();
        *families.entry(family.clone()).or_default() += 1;
        let (Some(kind), Some(card)) = (t.told("sourceKind").sym(), t.card) else {
            *kept.entry(family).or_default() += 1;
            continue;
        };
        copies += 1;
        let base = Sym::from(t.id.as_str().replacen(&format!("^{kind}"), "", 1));
        let mut apart: Vec<&'static str> = vec![];
        if let Some(from) = net.transitions.listed(base).filter(|u| u.id != t.id) {
            let arcs = |all: &[(Sym, deepdeck_net::Expr)]| -> Vec<_> {
                all.iter()
                    .map(|(p, w)| (renamed(*p, &card, &kind), *w))
                    .collect()
            };
            if arcs(&from.inputs) != t.inputs {
                apart.push("inputs");
            }
            if arcs(&from.reads) != t.reads {
                apart.push("reads");
            }
            if arcs(&from.outputs) != t.outputs {
                apart.push("outputs");
            }
            if from.guards != t.guards {
                apart.push("guards");
            }
            if from.generic != t.generic {
                apart.push("generic");
            }
            if from.resets != t.resets {
                apart.push("resets");
            }
            if from.transfers != t.transfers {
                apart.push("transfers");
            }
            if (
                from.urgent,
                from.priority,
                from.max_fires,
                from.last_resort,
                from.batch,
                from.kind,
            ) != (
                t.urgent,
                t.priority,
                t.max_fires,
                t.last_resort,
                t.batch,
                t.kind,
            ) {
                apart.push("way");
            }
            let known =
                |u: &deepdeck_net::Transition| u.provenance.without(&["sourceKind", "merged"]);
            if known(from) != known(t) {
                apart.push("told");
            }
        } else {
            apart.push("no first one");
        }
        if apart.is_empty() {
            same += 1;
            continue;
        }
        *kept.entry(family).or_default() += 1;
        for what in apart {
            *told.entry(what).or_default() += 1;
            let some = shown.entry(what).or_default();
            if some.len() < 4 {
                some.push(t.id.to_string());
            }
        }
    }
    println!(
        "COPIES|{title}|{copies}|equal to the first one renamed {same}|moves without those {}",
        net.transitions.len() - same
    );
    println!("APART|{title}|{told:?}");
    for (what, some) in shown {
        println!("SHOWN|{title}|{what}|{some:?}");
    }
    for (name, all) in [("ALL", families), ("KEPT", kept)] {
        let mut most: Vec<_> = all.into_iter().collect();
        most.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        println!("{name}|{title}|{:?}", &most[..most.len().min(12)]);
    }
    // the sources, and what each may aim at: how the rest of an ability's moves grows
    let mut acts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for t in net
        .transitions
        .values()
        .filter(|t| t.is("activate") && !t.id.starts_with("equip"))
    {
        let name = format!(
            "{} {}",
            t.side.unwrap_or("".into()),
            t.card.unwrap_or("".into())
        );
        let held = acts.entry(name).or_default();
        if t.told("sourceKind").sym().is_some() {
            held.1 += 1
        } else {
            held.0 += 1
        }
    }
    println!("ACTS (first ones, copies)|{title}|{acts:?}");
}
