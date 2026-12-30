//! Temporary, never merged: the size, the build time and the fingerprint of the net of two public lists.
//! `net_size <list> <other list> <plain|told|bare|one|four> <builds>`

use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_net::build::builder::{build_petri_net, build_short_net};
use deepdeck_net::shields::{Models, written_for};
use deepdeck_net::stop::{Breath, Stop, catching};
use deepdeck_net::{Ir, Sym};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use std::collections::BTreeMap;
use std::fmt::{Debug, Write};
use std::hash::{DefaultHasher, Hasher};
use std::time::Instant;

type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

/// What is written goes to the hash at once: a whole net as text would not fit in memory.
struct Mark(DefaultHasher);
impl Write for Mark {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.write(text.as_bytes());
        Ok(())
    }
}
fn add(mark: &mut Mark, held: &impl Debug) {
    write!(mark, "{held:?};").expect("a hash takes all");
}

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

/// The compact net: its size, then with one and with four of the states a creature may be in.
fn short(title: &str, mine: &[Ir], theirs: &[Ir]) {
    let start = Instant::now();
    let net = build_short_net(mine, theirs, false, 0, None, &Breath::default());
    let ms = start.elapsed().as_millis();
    let net = std::sync::Arc::new(net);
    let mut by_kind: BTreeMap<Sym, usize> = BTreeMap::new();
    for t in net.transitions.values() {
        let family = t.id.as_str().split(':').next().unwrap_or("");
        *by_kind.entry(Sym::from(family)).or_default() += 1;
    }
    println!(
        "SHORT|{title}|moves {}|places {}|kinds {}|ms {ms}",
        net.transitions.len(),
        net.places.len(),
        net.kinds.len()
    );
    let mut most: Vec<_> = by_kind.into_iter().collect();
    most.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("SHORT|{title}|families {:?}", &most[..most.len().min(8)]);
    let Some(models) = Models::new(&net) else {
        return;
    };
    let models = std::sync::Arc::new(models);
    let every = models.every(1);
    for n in [0, 1, 4] {
        // (spread over the kinds, not four letters of one)
        let step = (every.len() / 5).max(1);
        let held: Vec<_> = every.iter().copied().step_by(step).take(n).collect();
        let start = Instant::now();
        let made = written_for(&net, &models, &held);
        println!(
            "SHORT|{title}|{} states written|moves {}|ms {}",
            held.len(),
            made.transitions.len(),
            start.elapsed().as_millis()
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mine, theirs, how, builds] = &args[..] else {
        panic!("net_size <list> <other list> <plain|told|bare> <builds>")
    };
    let of = |name: &str| {
        let cards = match name {
            "taxes" => &TAXES[..],
            "breakfast" => &BREAKFAST[..],
            "green" => &GREEN[..],
            _ => panic!("no such list: {name}"),
        };
        let gears = match how.as_str() {
            "bare" => 0,
            "one" => 1,
            "four" => 4,
            _ => 2,
        };
        deck(cards, how == "told", gears)
    };
    let (mine_cards, their_cards) = (of(mine), of(theirs));
    let title = format!("{mine} vs {theirs}, {how}");
    if builds == "short" {
        return short(&title, &mine_cards, &their_cards);
    }
    let build = |most: Option<usize>| {
        let breath = Breath::default();
        catching(|| build_petri_net(&mine_cards, &their_cards, false, 0, most, &breath))
    };
    // how far it grows is known even when it does not end
    let mut held = None;
    for most in [50_000, 200_000, 800_000, 3_200_000] {
        let start = Instant::now();
        match build(Some(most)) {
            Ok(net) => {
                held = Some(net);
                break;
            }
            Err(Stop::TooLarge(_)) => println!(
                "MORE|{title}|than {most} moves, after {} ms",
                start.elapsed().as_millis()
            ),
            Err(_) => panic!("{title}: stopped"),
        }
    }
    let Some(mut net) = held else { return };
    println!("BUILT|{title}|moves {}", net.transitions.len());
    let mut times = vec![];
    for _ in 0..builds.parse().expect("a number") {
        drop(net);
        let start = Instant::now();
        let Ok(made) = build(None) else {
            panic!("{title}: stopped")
        };
        times.push(start.elapsed().as_millis());
        net = made;
    }
    times.sort_unstable();
    let held = |mark: &str| {
        net.kinds
            .keys()
            .filter(|(_, k)| k.as_str().contains(mark))
            .count()
    };
    println!(
        "SIZE|{title}|moves {}|places {}|kinds {}|of them wearing {}|median ms {}",
        net.transitions.len(),
        net.places.len(),
        net.kinds.len(),
        held("+on:"),
        times[times.len() / 2],
    );
    let mut by_kind: BTreeMap<Sym, usize> = BTreeMap::new();
    let mut moves = Mark(DefaultHasher::new());
    for t in net.transitions.values() {
        add(&mut moves, t);
        let family = t.id.as_str().split(':').next().unwrap_or("");
        *by_kind.entry(Sym::from(family)).or_default() += 1;
    }
    let mut rest = Mark(DefaultHasher::new());
    add(&mut rest, &net.places);
    for ((side, kind), info) in net.kinds.iter() {
        add(&mut rest, &info.to_ir(*side, *kind));
    }
    println!(
        "MARK|{title}|moves {:016x}|places and kinds {:016x}",
        moves.0.finish(),
        rest.0.finish()
    );
    let mut most: Vec<_> = by_kind.into_iter().collect();
    most.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("FAMILIES|{title}|{:?}", &most[..most.len().min(14)]);
    let said: Vec<_> = net
        .unclassified
        .iter()
        .filter(|(k, _)| k.as_str().contains("quip"))
        .collect();
    println!("SAID|{title}|{said:?}");
}
