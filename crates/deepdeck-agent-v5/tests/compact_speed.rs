//! MEASURE ONLY, never merged: the net v5 reads and the compact one, on public lists: the same search on both, for two seconds and
//! to its end; then games played with random choices, to see how many states a net has to write.

use super::attack_declaration::position;
use deepdeck_agent_v5::search::scenarios::ScenarioSearch;
use deepdeck_agent_v5::search::seat::Seat;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{
    CardDefinition, DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine,
    GameSetup, GameState, PlayerDeck,
};
use deepdeck_net::build::builder::{build_petri_net, build_short_net};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::expr::Node;
use deepdeck_net::shields::{CAUSES, grow, written_for};
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Arcs, Expr, Ir, Live, Marking, Sym, Transition, ir, marking_key};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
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

/// The most memory this process has held, in MiB (Linux).
fn peak() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    let kib = line.and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok());
    kib.unwrap_or(0) / 1024
}
fn cards(name: &str) -> &'static [Printed] {
    match name {
        // "few": the cards of it that give protection, and what they answer
        "taxes" | "few" => &TAXES,
        "breakfast" => &BREAKFAST,
        "green" => &GREEN,
        "elves" => &ELVES,
        "post" => &POST,
        _ => panic!("no such list: {name}"),
    }
}
/// Four copies of each card, one of each Equipment.
fn definitions(name: &str) -> Vec<CardDefinition> {
    let few = [
        "Mother of Runes",
        "Giver of Runes",
        "Thalia, Guardian of Thraben",
        "Umezawa's Jitte",
        "Swords to Plowshares",
        "Plains",
    ];
    let each = cards(name).iter();
    let each = each.filter(|card| name != "few" || few.contains(&card.0));
    each.flat_map(|card| {
        let copies = if card.1.contains("Equipment") { 1 } else { 4 };
        vec![compiled(*card); copies]
    })
    .collect()
}
fn compiled((name, type_line, cost, size, text): Printed) -> CardDefinition {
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
            oracle_text: Some(text.into()),
            layout: None,
            faces: vec![],
        },
    };
    compile_playable_card(card)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .card
}
fn read(deck: &[CardDefinition]) -> Vec<Ir> {
    let json = serde_json::to_string(deck).expect("definitions");
    Ir::parse(&json).expect("definitions").items().to_vec()
}
fn board(name: &str) -> &'static [&'static str] {
    match name {
        "taxes" => &[
            "Giver of Runes",
            "Mother of Runes",
            "Thalia, Guardian of Thraben",
            "Stoneforge Mystic",
        ],
        "few" => &[
            "Giver of Runes",
            "Mother of Runes",
            "Thalia, Guardian of Thraben",
        ],
        "breakfast" => &[
            "Nomads en-Kor",
            "Cephalid Illusionist",
            "Stoneforge Mystic",
            "Narcomoeba",
        ],
        "elves" => &[
            "Quirion Ranger",
            "Wirewood Symbiote",
            "Nettle Sentinel",
            "Priest of Titania",
        ],
        "post" => &["Primeval Titan"],
        _ => &["Grizzly Bears", "Llanowar Elves"],
    }
}

type Best = Option<(bool, f64, Vec<Sym>)>;

/// The places a weight reads.
fn read_by(w: Expr, out: &mut Vec<Sym>) {
    match w.node() {
        Node::Lin(sum) => out.extend(sum.terms.iter().map(|t| t.place)),
        Node::Unless(place, inner) => {
            out.push(*place);
            read_by(*inner, out);
        }
        Node::Least(a, b) => {
            read_by(*a, out);
            read_by(*b, out);
        }
    }
}
/// The places of each part of a move.
fn parts_of(t: &Transition) -> Vec<(&'static str, Vec<Sym>)> {
    let arcs = |arcs: &Arcs| {
        let mut out = vec![];
        for (place, w) in arcs {
            out.push(*place);
            read_by(*w, &mut out);
        }
        out
    };
    let mut guards = vec![];
    for g in &t.guards {
        guards.push(g.place);
        read_by(g.rhs, &mut guards);
    }
    vec![
        ("inputs", arcs(&t.inputs)),
        ("reads", arcs(&t.reads)),
        ("guards", guards),
        ("outputs", arcs(&t.outputs)),
        ("resets", t.resets.clone()),
        (
            "transfers",
            t.transfers.iter().flat_map(|(a, b)| [*a, *b]).collect(),
        ),
        ("generic", {
            let mut out = vec![];
            if let Some((_, w)) = t.generic {
                read_by(w, &mut out);
            }
            out
        }),
    ]
}
/// What growing changed in the moves that were there: how many, and by what they read or write more, by zone.
#[derive(Default)]
struct Changes {
    grown: usize,
    states: usize,
    there: usize,
    added: usize,
    gone: usize,
    changed: usize,
    most: usize,
    by: BTreeMap<String, (usize, Sym)>,
    /// By the parts that differ, whatever they name.
    parts: BTreeMap<String, usize>,
    /// Seconds to grow, to grow the net alone (the rest is its kernel), to write it all again and prepare it.
    growing: f64,
    alone: f64,
    whole: f64,
    /// Rows written again by the kernel, items of room they left.
    lost: usize,
}
/// Seconds spent in each stage of the writing of a net, since the last look.
static STAGES: Mutex<BTreeMap<&'static str, f64>> = Mutex::new(BTreeMap::new());
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
fn stages(what: &str) {
    let held = std::mem::take(&mut *STAGES.lock().unwrap());
    let told: Vec<String> = held
        .iter()
        .map(|(name, s)| format!("{name} {s:.3} s"))
        .collect();
    println!("STAGES|{what}|{}", told.join("|"));
    // (all since the search began)
    let causes = CAUSES.lock().unwrap();
    let told: Vec<String> = causes
        .iter()
        .map(|(why, (n, s))| format!("{why} {n} in {s:.3} s"))
        .collect();
    println!("CAUSES|{what}|{}", told.join("|"));
}
/// The whole net written for the states of `after`: the seconds it takes, and the same net.
fn anew(before: &Live, after: &Live) -> (f64, f64) {
    let states = after.states.as_ref().expect("states");
    let held = std::mem::take(&mut *STAGES.lock().unwrap());
    let causes = CAUSES.lock().unwrap().clone();
    let clock = Instant::now();
    let whole = Live::new(Arc::new(written_for(
        &states.base,
        &states.models,
        &states.held,
    )));
    let whole_in = clock.elapsed().as_secs_f64();
    let (a, b) = (&after.transitions, &whole.transitions);
    assert_eq!(a.len(), b.len(), "as many moves");
    assert!(
        a.values().zip(b.values()).all(|(a, b)| a == b),
        "the same moves in order"
    );
    assert!(after.places.keys().eq(whole.places.keys()), "places");
    let clock = Instant::now();
    let alone = grow(before.net(), &states.held);
    let alone_in = clock.elapsed().as_secs_f64();
    drop(alone);
    *STAGES.lock().unwrap() = held;
    *CAUSES.lock().unwrap() = causes;
    (whole_in, alone_in)
}
impl Changes {
    fn see(&mut self, before: &Live, after: &Live, took: f64) {
        let (whole, alone) = anew(before, after);
        self.whole += whole;
        self.alone += alone;
        self.growing += took;
        self.lost = after.lost();
        let held = |net: &Live| net.states.as_ref().map_or(0, |s| s.held.len());
        self.grown += 1;
        self.states += held(after) - held(before);
        self.there += before.transitions.len();
        let mut changed = 0;
        let mut same = 0;
        for t in after.transitions.values() {
            let Some(was) = before.transitions.listed(t.id) else {
                self.added += 1;
                continue;
            };
            same += 1;
            if Arc::ptr_eq(was, t) || **was == **t {
                continue;
            }
            changed += 1;
            let mut why = BTreeSet::new();
            let parts = [
                ("inputs", was.inputs != t.inputs),
                ("reads", was.reads != t.reads),
                ("guards", was.guards != t.guards),
                ("outputs", was.outputs != t.outputs),
                ("resets", was.resets != t.resets),
                ("transfers", was.transfers != t.transfers),
                ("generic", was.generic != t.generic),
                ("told", was.provenance != t.provenance),
                ("paid", was.paid != t.paid),
            ];
            let differ: Vec<&str> = parts.iter().filter(|(_, d)| *d).map(|(p, _)| *p).collect();
            *self.parts.entry(differ.join("+")).or_insert(0) += 1;
            for ((part, old), (_, new)) in parts_of(was).into_iter().zip(parts_of(t)) {
                let more = |a: &[Sym], b: &[Sym], sign: &str, why: &mut BTreeSet<String>| {
                    let b: BTreeSet<Sym> = b.iter().copied().collect();
                    let more = a.iter().filter(|p| !b.contains(p));
                    why.extend(more.map(|p| {
                        let zone = p.as_str().split(':').next().unwrap_or("");
                        format!("{sign}{part}:{zone}")
                    }));
                };
                more(&new, &old, "+", &mut why);
                more(&old, &new, "-", &mut why);
            }
            let why: Vec<String> = why.into_iter().collect();
            let why = if why.is_empty() {
                "same places".into()
            } else {
                why.join(" ")
            };
            self.by.entry(why).or_insert((0, t.id)).0 += 1;
        }
        self.gone += before.transitions.len() - same;
        self.changed += changed;
        self.most = self.most.max(changed);
    }
    fn tell(&self, what: &str, net: &Live) {
        let sizes = net.states.as_ref().map(|s| s.models.sizes());
        println!(
            "CHANGES|{what}|grown {} times, {} states|moves there before, on average {}|added {}|gone {}|changed {}, {} at most in one|\
             moves of the models (plain, counting, of one) {sizes:?}",
            self.grown,
            self.states,
            self.there / self.grown.max(1),
            self.added,
            self.gone,
            self.changed,
            self.most,
        );
        println!(
            "GROWTH|{what}|growing {:.3} s, of which its kernel {:.3} s|written whole and prepared each time {:.3} s|\
             room lost {} items",
            self.growing,
            self.growing - self.alone,
            self.whole,
            self.lost
        );
        for (parts, n) in &self.parts {
            println!("PARTS|{what}|{n}|{parts}");
        }
        let mut by: Vec<_> = self.by.iter().collect();
        by.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
        for (why, (n, one)) in by.into_iter().take(25) {
            println!("WHY|{what}|{n}|{why}|{one}");
        }
    }
}

/// The same search begun again on a grown net each time a state is missing, for this many seconds. They count from the first
/// time the net is ready to be read, as an agent is ready before its first decision; beginning again counts in them.
fn search(what: &str, start: &Rc<Live>, places: &[(&str, &str)], most: f64) -> Rc<Live> {
    CAUSES.lock().unwrap().clear();
    let mut net = start.clone();
    let (mut lost, mut again, mut writing, mut preparing) = (0.0, 0, 0.0, 0.0);
    let mut first = 0.0;
    let mut clock: Option<Instant> = None;
    // (looked at on its own runs: it takes time)
    let mut changes = std::env::var("CHANGES").is_ok().then(Changes::default);
    loop {
        let begun = Instant::now();
        let held: RefCell<Option<Rc<WinShare>>> = RefCell::new(None);
        let ready: Cell<f64> = Cell::new(0.0);
        let since: Cell<Option<Instant>> = Cell::new(clock);
        let made = catching(|| {
            let mut root = position(&net, "me", "opponent", places);
            root.set("lifeLost:opponent".into(), 6.0);
            let seat = Rc::new(Seat::new(net.clone(), "me".into(), None, None, None));
            let zero = begun;
            // how far it is, every ten seconds
            let told = Cell::new(10.0);
            let reader: Rc<RefCell<Weak<WinShare>>> = Rc::default();
            let of = reader.clone();
            let name = what.to_string();
            let now = Rc::new(move || {
                let t = zero.elapsed().as_secs_f64();
                if t >= told.get() {
                    told.set(told.get() + 10.0);
                    if let Some(share) = of.borrow().upgrade() {
                        let (read, wide) = (share.readings.get(), share.block_sets.get());
                        println!(
                            "PROGRESS|{name}|{t:.1} s|positions read {read}|block sets {wide}"
                        );
                    }
                }
                t
            });
            let share = Rc::new(WinShare::new(seat, None, now));
            *held.borrow_mut() = Some(share.clone());
            *reader.borrow_mut() = Rc::downgrade(&share);
            let lines = Rc::new(ScenarioSearch::new(share, 2, 64, 32, 6, false));
            ready.set(begun.elapsed().as_secs_f64());
            let from = since.get().unwrap_or_else(Instant::now);
            since.set(Some(from));
            let left = (most - from.elapsed().as_secs_f64()).max(0.0);
            let read = lines.choose(
                &root, None, false, None, true, left, None, None, true, false, false,
            );
            let stopped = read.cut;
            let passes = format!(
                "passes {}, {:?}, left out {:?}",
                read.passes, read.reach, read.limits
            );
            let best = read.best.map(|best| {
                let steps: Vec<Sym> = best.steps.iter().map(|s| s.transition).collect();
                (best.sure, best.value, steps)
            });
            (stopped, read.lines.len(), passes, best)
        });
        clock = since.get();
        if again == 0 {
            first = ready.get();
        } else {
            preparing += ready.get();
        }
        let readings = held.borrow().as_ref().map_or(0, |s| s.readings.get());
        match made {
            Ok((stopped, lines, passes, best)) => {
                let best: Best = best;
                println!(
                    "SEARCH|{what}|{}|{:.3} s|positions read {readings}|lines {lines}|{passes}|ready first {first:.3} s, again {preparing:.3} s|\
                     begun again {again}, {lost:.3} s of reading lost|growing {writing:.3} s|moves {}|peak {} MiB|{best:?}",
                    if stopped { "cut" } else { "finished" },
                    clock.expect("it was ready").elapsed().as_secs_f64(),
                    net.transitions.len(),
                    peak()
                );
                // how many places each part names, and how many of the transfers are of a fight
                let mut parts: BTreeMap<&str, usize> = BTreeMap::new();
                for t in net.transitions.values() {
                    for (part, places) in parts_of(t) {
                        *parts.entry(part).or_insert(0) += places.len();
                    }
                    let fight = t.transfers.iter().filter(|(a, _)| {
                        let zone = a.as_str().split(':').next().unwrap_or("");
                        deepdeck_net::zones::COMBAT_SCRATCH.contains(&zone)
                    });
                    *parts.entry("transfers of a fight").or_insert(0) += 2 * fight.count();
                }
                println!("NAMED|{what}|places {}|{parts:?}", net.places.len());
                if let Some(changes) = &changes {
                    changes.tell(what, &net);
                }
                return net;
            }
            Err(Stop::Unwritten) => {
                lost += begun.elapsed().as_secs_f64() - ready.get();
                again += 1;
                let wrote = Instant::now();
                *LAST.lock().unwrap() = Some(wrote);
                let before = net.clone();
                net = Rc::new(net.grown());
                let took = wrote.elapsed().as_secs_f64();
                writing += took;
                stages(what);
                println!(
                    "ROOM|{what}|time {again}|kernel {} MiB, was {} MiB|{} items left behind, were {}|moves {}|peak {} MiB",
                    net.kernel_bytes() >> 20,
                    before.kernel_bytes() >> 20,
                    net.lost(),
                    before.lost(),
                    net.transitions.len(),
                    peak()
                );
                if let Some(changes) = &mut changes {
                    changes.see(&before, &net, took);
                    println!(
                        "GREW|{what}|time {again}|{took:.3} s|so far: {:.3} s, of which the kernel {:.3} s, whole each time {:.3} s|\
                         moves {}|changed {}, added {}",
                        changes.growing,
                        changes.growing - changes.alone,
                        changes.whole,
                        net.transitions.len(),
                        changes.changed,
                        changes.added
                    );
                }
            }
            Err(stop) => raise(stop),
        }
    }
}

/// `MEASURE`: "<list> <other list> <own|short>".
#[test]
fn a_measure_of_the_two_nets() {
    let Ok(what) = std::env::var("MEASURE") else {
        return;
    };
    let words: Vec<&str> = what.split(' ').collect();
    let [mine, theirs, form] = words[..] else {
        panic!("MEASURE is two lists and a form")
    };
    let build = if form == "own" {
        build_petri_net
    } else {
        build_short_net
    };
    // (`LAST` is set as a net begins to grow; writing one whole does not set it, and is not kept)
    let breath = Breath::default().looking(|name, _| {
        let now = Instant::now();
        if let Some(last) = LAST.lock().unwrap().replace(now) {
            *STAGES.lock().unwrap().entry(name).or_insert(0.0) += (now - last).as_secs_f64();
        }
    });
    let clock = Instant::now();
    let net = build(
        &read(&definitions(mine)),
        &read(&definitions(theirs)),
        false,
        0,
        None,
        &breath,
    );
    let built = clock.elapsed().as_secs_f64();
    let clock = Instant::now();
    let net = Rc::new(Live::new(Arc::new(net)));
    println!(
        "BUILT|{what}|{built:.3} s, ready {:.3} s|moves {}|peak {} MiB",
        clock.elapsed().as_secs_f64(),
        net.transitions.len(),
        peak()
    );
    STAGES.lock().unwrap().clear();
    let places: Vec<(&str, &str)> = board(mine)
        .iter()
        .map(|c| ("me", *c))
        .chain(board(theirs).iter().map(|c| ("opponent", *c)))
        .collect();
    if std::env::var("CHANGES").is_err() {
        search(&format!("{what}, 2 s"), &net, &places, 2.0);
    }
    let grown = search(&format!("{what}, to its end"), &net, &places, 300.0);
    if form == "short" {
        // what it had to write is there from the start
        search(
            &format!("{what}, written before, 2 s"),
            &grown,
            &places,
            2.0,
        );
        search(
            &format!("{what}, written before, to its end"),
            &grown,
            &places,
            300.0,
        );
    }
}

/// Any choice, the same for the same seed.
struct Random<'a> {
    seed: u64,
    look: &'a mut dyn FnMut(&GameState, &EngineDecisionRequest),
}
impl DecisionProvider for Random<'_> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (self.look)(state, request);
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        Ok((self.seed % request.options.len().max(1) as u64) as usize)
    }
}

fn marking(net: &Live, state: &GameState) -> Marking {
    let mut shown = serde_json::to_value(state).expect("a state");
    let stats = GameEngine::calculated_permanent_stats(state);
    shown["calculatedStats"] = serde_json::to_value(stats).expect("stats");
    let observation = Ir::parse(&shown.to_string()).expect("a state");
    marking_from_decision(
        net,
        &ir!({"playerId": "me", "observation": observation}),
        None,
    )
}
fn missed(net: &Live) -> usize {
    net.states.as_ref().map_or(0, |s| s.missed().len())
}
/// The states one move away that `net` has no moves for, then those two moves away, and the time to write the first ones.
fn ahead(net: &Live, now: &Marking) -> (usize, usize, f64, usize) {
    let near = net.grown();
    let moves = near.enabled_transitions(now);
    for t in &moves {
        let _ = catching(|| near.settle(&near.fire(now, t)));
    }
    let one = missed(&near);
    let clock = Instant::now();
    let far = near.grown();
    let wrote = clock.elapsed().as_secs_f64();
    let mut seen = BTreeSet::new();
    for t in &moves {
        let t = far.transitions.need(t.id);
        let Ok(next) = catching(|| far.settle(&far.fire(now, &t))) else {
            continue;
        };
        if !seen.insert(format!("{:?}", marking_key(&next))) {
            continue;
        }
        for u in far.enabled_transitions(&next) {
            let _ = catching(|| far.settle(&far.fire(&next, &u)));
        }
    }
    (one, missed(&far), wrote, moves.len())
}

/// `GAMES`: "<list> <other list>": the compact net along games of six turns.
#[test]
fn a_measure_along_games() {
    let Ok(what) = std::env::var("GAMES") else {
        return;
    };
    let (mine, theirs) = what.split_once(' ').expect("two lists");
    let decks = [definitions(mine), definitions(theirs)];
    let base = build_short_net(
        &read(&decks[0]),
        &read(&decks[1]),
        false,
        0,
        None,
        &Breath::default(),
    );
    let base = Live::new(Arc::new(base));
    println!(
        "START|{what}|moves {}|peak {} MiB",
        base.transitions.len(),
        peak()
    );
    for seed in 1..=4u64 {
        let players = ["me", "opponent"].into_iter().zip(&decks);
        let setup = GameSetup {
            players: players
                .map(|(id, cards)| PlayerDeck {
                    id: id.into(),
                    name: id.into(),
                    starting_life: 20,
                    cards: cards.clone(),
                })
                .collect(),
            opening_hand_size: 7,
            starting_player: 0,
        };
        let mut engine = GameEngine::new(setup, seed).expect("a setup");
        let (mut net, mut grew, mut slowest, mut asked) = (base.fork(), 0, 0.0f64, 0);
        for turn in 1..=6 {
            let mut near = vec![];
            let mut look = |state: &GameState, request: &EngineDecisionRequest| {
                if request.kind != DecisionKind::Priority || request.player_id != "me" {
                    return;
                }
                asked += 1;
                let now = loop {
                    match catching(|| net.settle(&marking(&net, state))) {
                        Ok(now) => break now,
                        Err(Stop::Unwritten) => {
                            let clock = Instant::now();
                            net = net.grown();
                            grew += 1;
                            slowest = slowest.max(clock.elapsed().as_secs_f64());
                        }
                        Err(stop) => raise(stop),
                    }
                };
                if asked % 8 == 1 {
                    near.push(ahead(&net, &now));
                }
            };
            let mut script = Random {
                seed: seed * 7919 + turn,
                look: &mut look,
            };
            let ended = engine.run_next_turn_dyn(&mut script, 40);
            println!(
                "TURN|{what}|game {seed}, turn {turn}|states written {}|moves {}|grown {grew} times, {slowest:.3} s at most|\
                 peak {} MiB|(states one move away, two, s to write, moves) {near:?}{}",
                net.states.as_ref().map_or(0, |s| s.held.len()),
                net.transitions.len(),
                peak(),
                ended
                    .err()
                    .map_or(String::new(), |e| format!("|the game stopped: {e:?}"))
            );
        }
    }
}
