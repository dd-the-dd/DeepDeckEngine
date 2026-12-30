//! A card put onto the battlefield face down (cloak, CR 701.58a): what the net makes of it, and where it goes when it leaves,
//! are the Engine's.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::sym;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const COAT: Printed = (
    "Cryptic Coat",
    "Artifact — Equipment",
    "{2}{U}",
    "",
    "When this Equipment enters, cloak the top card of your library, then attach this Equipment to it.\nEquipped creature gets +1/+0 and can't be blocked.\n{1}{U}: Return this Equipment to its owner's hand.",
);
const KILL: Printed = (
    "Plain Kill",
    "Instant",
    "{0}",
    "",
    "Destroy target creature.",
);
const BOUNCE: Printed = (
    "Plain Bounce",
    "Instant",
    "{0}",
    "",
    "Return target creature to its owner's hand.",
);
const EXILE: Printed = (
    "Plain Exile",
    "Instant",
    "{0}",
    "",
    "Exile target creature.",
);
const SWEEP: Printed = (
    "Plain Sweep",
    "Sorcery",
    "{0}",
    "",
    "Destroy all creatures.",
);

/// What I have on the battlefield, by place, and how many cards I have elsewhere.
fn held(marking: &Marking) -> Vec<String> {
    let mut held: Vec<String> = marking
        .iter()
        .filter(|(p, v)| {
            let zones = [
                "new:me:",
                "bf:me:",
                "tapped:me:",
                "loose:me",
                "carry:me",
                "boost:me",
            ];
            *v != 0.0 && zones.iter().any(|z| p.starts_with(z))
        })
        .map(|(p, v)| format!("{p}={v}"))
        .collect();
    held.sort();
    let counts = ["creatures", "perms", "lib", "gy", "hand"];
    held.extend(counts.map(|c| format!("{c}={}", marking.at(sym!("{c}:me")))));
    held
}

/// The Coat cast with this many cards in my library, then these spells: after each, the net's move gives what the Engine has.
fn cloaked(library: usize, then: &[Printed]) {
    let mut deck = vec![COAT; 4];
    deck.extend(
        then.iter()
            .filter(|c| c.0 != COAT.0)
            .flat_map(|card| [*card; 4]),
    );
    deck.extend([SWAMP; 24]);
    let table = Table::new(&deck, &[SWAMP; 24]);
    let hand: Vec<Value> = std::iter::once(&COAT)
        .chain(then)
        .map(|card| json!({"definitionId": card.0}))
        .collect();
    let swamps = |n: usize| vec![json!({"definitionId": "Swamp"}); n];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": ["U", "U", "U", "U", "U", "U"], "hand": hand, "library": swamps(library)},
        {"playerId": "opponent", "life": 20, "library": swamps(15)},
    ]});
    let casts: Vec<&str> = std::iter::once(COAT.0)
        .chain(then.iter().map(|card| card.0))
        .collect();
    // my main phase before each cast and after the last
    let mut shown: Vec<GameState> = vec![];
    let _ = table.try_turns(&position, 1, |state, request| {
        let quiet = [
            ActionKind::PassPriority,
            ActionKind::FinishAttackers,
            ActionKind::FinishBlockers,
        ];
        let idle = request.options.iter().position(|o| quiet.contains(&o.kind));
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        if !mine || !state.stack.is_empty() {
            return idle.or(Some(0));
        }
        shown.push(state.clone());
        let name = casts.get(shown.len() - 1)?;
        let cast = request.options.iter().position(|o| {
            let id = o.card_instance_id.as_ref();
            o.kind == ActionKind::CastSpell && id.is_some_and(|id| name_of(state, id) == *name)
        });
        Some(cast.unwrap_or_else(|| panic!("the Engine does not offer {name}")))
    });
    assert_eq!(shown.len(), casts.len() + 1, "every spell resolved");
    // from what the Engine has before each, and from what the net's own moves have left
    let mut left: Option<Marking> = None;
    for (name, states) in casts.iter().zip(shown.windows(2)) {
        let read = table.marking(&states[0], "me");
        let after = held(&table.marking(&states[1], "me"));
        assert!(
            !after.iter().any(|p| p.contains("unlisted")),
            "a creature the net does not know: {after:?}"
        );
        for before in std::iter::once(read).chain(left.take()) {
            let moves = table.net.enabled_transitions(&before);
            let casts: Vec<_> = moves
                .iter()
                .filter(|t| t.is("cast") && t.card == Some(Sym::from(*name)))
                .collect();
            assert!(!casts.is_empty(), "the net does not cast {name}");
            for t in casts {
                let made = table.net.settle(&table.net.fire(&before, t));
                assert_eq!(held(&made), after, "{}", t.id);
                left = Some(made);
            }
        }
    }
    let said = |key: &str| table.net.unclassified.contains_key(&Sym::from(key));
    assert!(said("faceDown:turnedUp"), "what it does not do is said");
    assert!(!said("entersAttached"));
}

#[test]
fn the_top_card_enters_and_wears_the_equipment() {
    cloaked(15, &[]);
}
#[test]
fn with_no_library_nothing_enters() {
    cloaked(0, &[]);
}
#[test]
fn destroyed_it_is_a_card_in_the_graveyard() {
    cloaked(15, &[KILL]);
}
#[test]
fn it_goes_back_to_the_hand() {
    cloaked(15, &[BOUNCE]);
}
#[test]
fn it_is_exiled() {
    cloaked(15, &[EXILE]);
}
#[test]
fn it_dies_with_all_the_others() {
    cloaked(15, &[SWEEP]);
}

/// The next one is a new object: it has its own Equipment's bonus, and nothing the first one had.
#[test]
fn another_one_has_nothing_of_the_first() {
    cloaked(15, &[KILL, COAT]);
    cloaked(15, &[EXILE, COAT]);
}

/// The moves of another Equipment, in their order, are the ones it has without the Coat; none is left that would attach the
/// Coat, which nothing asks to equip.
#[test]
fn another_equipment_keeps_its_moves() {
    const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
    const GEAR: Printed = (
        "Plain Gear",
        "Artifact — Equipment",
        "{1}",
        "",
        "Equipped creature gets +1/+1.\nEquip {5}",
    );
    let moves = |fourth: Printed| -> (Vec<String>, bool) {
        let mut deck = vec![GEAR, BEARS, BEARS, fourth];
        deck.extend([SWAMP; 24]);
        let table = Table::new(&deck, &[SWAMP; 24]);
        let all = table.net.transitions.values();
        let gear = all
            .filter(|t| t.card == Some(Sym::from(GEAR.0)))
            .map(|t| t.id.to_string())
            .filter(|id| !id.contains("Face-down creature"))
            .collect();
        let request = sym!("equipReq:me:{}", COAT.0);
        let mut all = table.net.transitions.values();
        (gear, all.any(|t| t.takes(request)))
    };
    let (with, left) = moves(COAT);
    let (without, _) = moves(SWAMP);
    assert!(with.iter().any(|id| id.starts_with("attach:")), "{with:?}");
    assert_eq!(with, without);
    assert!(!left, "a move that nothing can ask for");
}
