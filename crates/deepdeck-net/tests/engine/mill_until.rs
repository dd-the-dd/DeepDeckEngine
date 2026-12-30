//! "Until they reveal a land card, then puts those cards into their graveyard": the whole library when it holds no land. A
//! modal card whose front is no land is none in a library (CR 712.8a).

use super::*;
use deepdeck_net::sym;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SPY: Printed = (
    "Balustrade Spy",
    "Creature — Vampire Rogue",
    "{3}{B}",
    "2/3",
    "Flying\nWhen this creature enters, target player reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard.",
);
const INFORMER: Printed = (
    "Undercity Informer",
    "Creature — Human Rogue",
    "{2}{B}",
    "2/3",
    "{1}, Sacrifice a creature: Target player reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard.",
);
const NARCOMOEBA: Printed = (
    "Narcomoeba",
    "Creature — Illusion",
    "{1}{U}",
    "1/1",
    "Flying\nWhen Narcomoeba is put into your graveyard from your library, you may put it onto the battlefield.",
);

/// The place where the process of this card waits to start over on `q`'s library.
fn request(table: &Table, card: &str, q: &str) -> deepdeck_net::Sym {
    let net = &table.net;
    let places = net.places_from(&format!("againReq:me:{card}:"));
    let of = |p: &&deepdeck_net::Sym| p.as_str().ends_with(&format!(":{q}"));
    let found: Vec<_> = places.iter().filter(of).copied().collect();
    let moves: Vec<String> = net
        .transitions
        .values()
        .filter(|t| t.card.is_some_and(|c| c.as_str() == card) && t.takes(sym!("lib:{q}")))
        .map(|t| {
            format!(
                "{} {} {:?} -> {:?}",
                t.id,
                t.provenance.repr(),
                t.inputs,
                t.outputs
            )
        })
        .collect();
    let rules = table.decks[0].iter().find(|c| c.name == card);
    let rules = serde_json::to_string(&rules.map(|c| &c.rules)).expect("rules");
    assert_eq!(
        found.len(),
        1,
        "{card} {q}: {places:?}\n{rules}\n{moves:#?}"
    );
    found[0]
}

#[test]
fn a_library_without_a_land_is_milled_whole() {
    for card in [SPY, INFORMER] {
        let table = Table::new(&[card, NARCOMOEBA, BEARS], &[SWAMP, BEARS]);
        let net = &table.net;
        let asked = request(&table, card.0, "me");
        let mut m = Marking::new();
        for (place, n) in [
            (asked, 1.0),
            (sym!("Alive:me"), 1.0),
            (sym!("Alive:opponent"), 1.0),
            (sym!("lib:me"), 9.0),
            (sym!("lib:me:Grizzly Bears"), 7.0),
            (sym!("lib:me:Narcomoeba"), 2.0),
        ] {
            m.set(place, n);
        }
        let all = net
            .transitions
            .values()
            .find(|t| t.takes(asked) && t.id.as_str().ends_with(":all"))
            .unwrap_or_else(|| panic!("{}: no move mills it whole", card.0));
        let after = net.fire(&m, all);
        let left =
            ["lib:me", "gy:me", "gy:me:Grizzly Bears", "gy:me:Narcomoeba"].map(|p| after.of(p));
        assert_eq!(left, [0.0, 9.0, 7.0, 2.0], "{}", card.0);
        // both Narcomoebas trigger
        let trigger = after
            .iter()
            .any(|(p, n)| p.as_str().starts_with("trig:me:Narcomoeba") && n == 2.0);
        assert!(trigger, "{:?}", after.iter().collect::<Vec<_>>());
    }
}

#[test]
fn a_library_with_a_land_stops_there() {
    let table = Table::new(&[SPY, NARCOMOEBA, BEARS], &[SWAMP, BEARS]);
    let net = &table.net;
    let asked = request(&table, "Balustrade Spy", "opponent");
    let again: Vec<_> = net
        .transitions
        .values()
        .filter(|t| t.told("passes").truthy() && *t.told("again").get("request") == Ir::from(asked))
        .collect();
    assert_eq!(again.len(), 1);
    let traits = again[0].told("again").get("traits");
    assert!(traits.get("Grizzly Bears").truthy(), "{}", traits.repr());
    assert!(!traits.get("Swamp").truthy(), "{}", traits.repr());
}
