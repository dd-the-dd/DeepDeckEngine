//! A creature type chosen as a permanent enters, its counters for each creature of that type and what they give (CR 614.12,
//! 607.2d, 613.4c, 122.1): played by the Engine, and by the net from the position before each spell, the same choice made.

use super::lasting::option_of;
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::kinds::{in_play_places, power_of, toughness_of};
use deepdeck_net::sym;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const KIN: Printed = (
    "Banner of Kinship",
    "Artifact",
    "{0}",
    "",
    "As this artifact enters, choose a creature type. This artifact enters with a fellowship counter on it for each creature you control of the chosen type.\nCreatures you control of the chosen type get +1/+1 for each fellowship counter on this artifact.",
);
const BEAR: Printed = ("Plain Bear", "Creature — Bear", "{0}", "2/2", "");
const SCOUT: Printed = ("Plain Scout", "Creature — Bear Scout", "{0}", "1/1", "");
const CAT: Printed = ("Plain Cat", "Creature — Cat", "{0}", "2/2", "");
const SHIFTER: Printed = (
    "Plain Shifter",
    "Creature — Shapeshifter",
    "{0}",
    "1/1",
    "Changeling",
);
const CALL: Printed = (
    "Plain Call",
    "Instant",
    "{0}",
    "",
    "Create a 2/2 green Bear creature token.",
);
const SHATTER: Printed = (
    "Plain Shatter",
    "Instant",
    "{0}",
    "",
    "Destroy target artifact.",
);
const SHOCK: Printed = (
    "Plain Shock",
    "Instant",
    "{0}",
    "",
    "Plain Shock deals 2 damage to target creature you control.",
);
const KILL: Printed = (
    "Plain Kill",
    "Instant",
    "{0}",
    "",
    "Destroy target creature you control.",
);

/// Every creature with its size, the counters of the chosen types, and the lasting bonuses of the kinds, in play or not.
fn sizes(net: &Live, marking: &Marking) -> Vec<String> {
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let places = in_play_places(net, *side, *kind);
        let there: f64 = places.iter().map(|p| marking.at(*p)).sum();
        if there > 0.0 {
            held.push(format!(
                "{side} {kind} x{there} {}/{} dmg {}",
                power_of(*side, *kind, info).value(marking),
                toughness_of(*side, *kind, info).value(marking),
                marking.at(sym!("dmg:{side}:{kind}")),
            ));
        }
    }
    let kept = ["boost:", "tough:", "typedCounters:", "faded:"];
    let marks = marking
        .iter()
        .filter(|(p, v)| *v != 0.0 && kept.iter().any(|zone| p.starts_with(zone)));
    held.extend(marks.map(|(p, v)| format!("{p} {v}")));
    held.sort();
    held
}

/// I have `mine` in play and cast `acts` one after the other, choosing the type `chosen`, which the net calls `class`. After
/// each one the net and the Engine have the same. The sizes in the end.
fn follows(
    form: Form,
    mine: &[Printed],
    acts: &[Printed],
    chosen: &str,
    class: &str,
) -> Vec<String> {
    // (one copy of each card but the creatures there several times; every type named is in the deck)
    let mut cards = [mine, acts].concat();
    cards.extend([BEAR, SCOUT, CAT]);
    cards.extend([SWAMP; 12]);
    let table = Table::formed(form, &cards, &[[BEAR].as_slice(), &[SWAMP; 12]].concat());
    let library = vec![json!({"definitionId": "Swamp"}); 6];
    let hand: Vec<Value> = acts.iter().map(|c| json!({"definitionId": c.0})).collect();
    let field = std::iter::once(at("Swamp", json!({})));
    let field = field.chain(
        mine.iter()
            .enumerate()
            .map(|(i, c)| at(c.0, json!({"localId": format!("{} {i}", c.0)}))),
    );
    let field: Vec<Value> = field.collect();
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": hand, "library": library, "battlefield": field},
        {"playerId": "opponent", "life": 20, "library": library,
         "battlefield": [at("Swamp", json!({"localId": "theirs"})), at(BEAR.0, json!({"localId": "their bear"}))]},
    ]});
    let wanted = format!("Choose {chosen}");
    let mut shown: Vec<GameState> = vec![];
    let _ = table.play(&position, |state, request| {
        let find = |is: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(is);
        if request.kind != DecisionKind::Priority {
            // (my own creature, when a spell asks for one: the first)
            return find(&|o| o.label == wanted).or(Some(0));
        }
        if request.player_id != "me" || !state.stack.is_empty() {
            return find(&|o| o.kind == ActionKind::PassPriority).or(Some(0));
        }
        shown.push(state.clone());
        let next = acts.get(shown.len() - 1)?;
        let cast = option_of(state, request, next.0);
        Some(cast.unwrap_or_else(|| panic!("the Engine does not offer {}", next.0)))
    });
    assert_eq!(shown.len(), acts.len() + 1, "every spell is cast");
    let read = |state: &GameState| table.whole(|| sizes(table.net(), &table.marking(state, "me")));
    for (i, act) in acts.iter().enumerate() {
        let expected = read(&shown[i + 1]);
        let ends = table.whole(|| {
            let (net, before) = (table.net(), table.marking(&shown[i], "me"));
            let casts = net.enabled_transitions(&before);
            let casts = casts
                .iter()
                .filter(|t| t.is("cast") && t.card == Some(Sym::from(act.0)));
            casts
                .filter(|t| act.0 != KIN.0 || t.told("chosenType").text() == class)
                .map(|t| sizes(net, &net.settle(&net.fire(&before, t))))
                .collect::<BTreeSet<_>>()
        });
        assert_eq!(
            ends,
            BTreeSet::from([expected]),
            "{form:?}, {} at {i}, {chosen} chosen: the net, then the Engine",
            act.0
        );
    }
    read(shown.last().expect("a state"))
}
fn both(mine: &[Printed], acts: &[Printed], chosen: &str, class: &str, has: &[&str], not: &[&str]) {
    for form in [Form::Agent, Form::Compact] {
        let end = follows(form, mine, acts, chosen, class);
        let find = |one: &str| end.iter().any(|held| held.starts_with(one));
        assert!(has.iter().all(|one| find(one)), "{form:?}: {end:?}");
        assert!(!not.iter().any(|one| find(one)), "{form:?}: {end:?}");
    }
}

/// As many counters as creatures of the type, and the other player's creature stays as it is.
#[test]
fn it_counts_the_creatures_of_the_type() {
    let theirs = "opponent Plain Bear x1 2/2";
    both(&[], &[KIN], "Bear", "Bear", &[theirs], &["typedCounters"]);
    both(
        &[BEAR],
        &[KIN],
        "Bear",
        "Bear",
        &["me Plain Bear x1 3/3", theirs],
        &[],
    );
    both(
        &[BEAR, BEAR, SCOUT, CAT],
        &[KIN],
        "Bear",
        "Bear",
        &[
            "me Plain Bear x2 5/5",
            "me Plain Scout x1 4/4",
            "me Plain Cat x1 2/2",
            theirs,
        ],
        &[],
    );
}
/// A creature that comes later has the bonus, and adds no counter; one of another type has nothing.
#[test]
fn the_number_is_fixed_as_it_enters() {
    both(
        &[BEAR],
        &[KIN, SCOUT, CAT, CALL],
        "Bear",
        "Bear",
        &[
            "me Plain Bear x1 3/3",
            "me Plain Scout x1 2/2",
            "me Plain Cat x1 2/2",
            "me Bear x1 3/3",
        ],
        &[],
    );
    // with none of them there as it enters, nothing ever
    both(
        &[CAT],
        &[KIN, BEAR],
        "Bear",
        "Bear",
        &["me Plain Bear x1 2/2"],
        &["typedCounters"],
    );
    // the last one gone, the next one has it
    both(
        &[SCOUT],
        &[KIN, KILL, BEAR],
        "Bear",
        "Bear",
        &["typedCounters:me:Banner of Kinship:Bear 1"],
        &[],
    );
}
/// A creature of several types counts for each, one with changeling for every type, a type of no other creature too.
#[test]
fn a_creature_counts_by_its_types() {
    both(
        &[BEAR, SCOUT],
        &[KIN],
        "Scout",
        "Scout",
        &["me Plain Bear x1 2/2", "me Plain Scout x1 2/2"],
        &[],
    );
    let every = [BEAR, SHIFTER];
    let bears = ["me Plain Bear x1 4/4", "me Plain Shifter x1 3/3"];
    both(&every, &[KIN], "Bear", "Bear", &bears, &[]);
    let shifter = ["me Plain Bear x1 2/2", "me Plain Shifter x1 2/2"];
    both(&every, &[KIN], "Goblin", "any", &shifter, &[]);
    both(&[BEAR], &[KIN], "Goblin", "any", &[], &["typedCounters"]);
}
/// The bonus goes with it (CR 122.2), and a creature whose damage is lethal then dies (CR 704.5g).
#[test]
fn the_bonus_goes_with_it() {
    let none = ["typedCounters", "boost:me", "tough:me", "faded"];
    let bear = ["me Plain Bear x1 2/2"];
    both(&[BEAR], &[KIN, SHATTER], "Bear", "Bear", &bear, &none);
    both(
        &[BEAR],
        &[KIN, SHOCK, SHATTER],
        "Bear",
        "Bear",
        &["opponent Plain Bear x1 2/2"],
        &["me Plain Bear", "typedCounters", "boost:me", "faded"],
    );
}

/// The parts of this card the net says it does not play, in a deck with these.
fn unread(cards: &[Printed]) -> Vec<Sym> {
    let table = Table::new(&[cards, &[SWAMP; 12]].concat(), &[SWAMP; 12]);
    let parts = table.net.unread.get(&Sym::from(KIN.0)).cloned();
    parts.unwrap_or_default()
}
#[test]
fn what_is_played_is_not_said_any_more() {
    assert_eq!(unread(&[KIN, BEAR]), Vec::<Sym>::new());
    let proliferate = ("Plain Spread", "Instant", "{0}", "", "Proliferate.");
    for (cards, part) in [
        (vec![KIN, KIN, BEAR], "typedCounters:oneOfSeveral@rules[0]"),
        (
            vec![KIN, BEAR, proliferate],
            "typedCounters:counters@rules[0]",
        ),
    ] {
        let told = unread(&cards);
        assert!(told.iter().any(|p| *p == *part), "{part}: {told:?}");
    }
}
/// A deck with no such card has none of its places.
#[test]
fn a_deck_without_it_has_nothing_of_it() {
    let table = Table::new(&[BEAR, SHOCK, SWAMP, SWAMP], &[SWAMP; 8]);
    assert!(table.net.chosen_types.is_empty());
    let kept = ["faded:", "typedCounters:"];
    let mut places = table.net.places.keys();
    assert!(!places.any(|p| kept.iter().any(|zone| p.starts_with(zone))));
}
