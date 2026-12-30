//! "Each player exiles all creature cards from their graveyard, then sacrifices all creatures they control, then puts all
//! cards they exiled this way onto the battlefield" (CR 608.2c, 101.4): the same board and the same triggers as the Engine.

use super::*;
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const EXCHANGE: Printed = (
    "Living Death",
    "Sorcery",
    "{3}{B}{B}",
    "",
    "Each player exiles all creature cards from their graveyard, then sacrifices all creatures they control, then puts all cards they exiled this way onto the battlefield.",
);
/// It sees each creature that enters with it (CR 603.6a).
const WARDEN: Printed = (
    "Soul Warden",
    "Creature — Human Cleric",
    "{W}",
    "1/1",
    "Whenever another creature enters, you gain 1 life.",
);
/// It sees each creature that dies with it (CR 603.10a).
const CUTTHROAT: Printed = (
    "Zulaport Cutthroat",
    "Creature — Human Rogue Ally",
    "{1}{B}",
    "1/1",
    "Whenever this creature or another creature you control dies, each opponent loses 1 life and you gain 1 life.",
);
const MISSIONARY: Printed = (
    "Lone Missionary",
    "Creature — Kor Monk",
    "{1}{W}",
    "2/1",
    "When this creature enters, you gain 4 life.",
);

/// Both players' battlefields and graveyards: `[mine, theirs]`.
fn position(battlefield: [&[&str]; 2], graveyard: [&[&str]; 2]) -> Value {
    let named = |cards: &[&str]| -> Vec<Value> {
        cards.iter().map(|c| json!({"definitionId": c})).collect()
    };
    let there = |whose: &str, cards: &[&str]| -> Vec<Value> {
        let each = cards.iter().enumerate();
        each.map(|(i, c)| at(c, json!({"localId": format!("{whose} {c}{i}")})))
            .collect()
    };
    let library = vec![json!({"definitionId": "Swamp"}); 15];
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": ["B", "B", "B", "B", "B"], "hand": named(&["Living Death"]),
         "battlefield": there("mine", battlefield[0]), "graveyard": named(graveyard[0]), "library": library},
        {"playerId": "opponent", "life": 20, "battlefield": there("theirs", battlefield[1]), "graveyard": named(graveyard[1]),
         "library": library},
    ]})
}

/// The board, the graveyards, the cards in exile and the life totals.
fn seen(marking: &Marking) -> Vec<String> {
    let mut places = vec![];
    for q in ["me", "opponent"] {
        for zone in ["creatures", "perms", "gy", "exile"] {
            places.push(format!("{zone}:{q}"));
        }
        for card in [BEARS, WARDEN, CUTTHROAT, MISSIONARY] {
            for zone in ["new", "bf", "gy"] {
                places.push(format!("{zone}:{q}:{}", card.0));
            }
        }
    }
    let places: Vec<&str> = places.iter().map(String::as_str).collect();
    let mut read = held(marking, &places);
    for q in ["me", "opponent"] {
        let of = |place: &str| marking.of(&format!("{place}:{q}"));
        let life = of("startLife") + of("lifeGained") - of("lifeLost");
        read.push(format!("life:{q}={life}"));
    }
    read
}

fn same(battlefield: [&[&str]; 2], graveyard: [&[&str]; 2]) -> Marking {
    let mut deck = vec![EXCHANGE; 4];
    for card in [BEARS, WARDEN, CUTTHROAT, MISSIONARY] {
        deck.extend([card; 4]);
    }
    deck.extend([SWAMP; 40]);
    let table = Table::new(&deck, &deck);
    let position = position(battlefield, graveyard);
    let cast_of = |state: &GameState, request: &EngineDecisionRequest| {
        request.options.iter().position(|o| {
            let own = o.card_instance_id.as_ref();
            o.kind == ActionKind::CastSpell
                && own.is_some_and(|id| name_of(state, id) == "Living Death")
        })
    };
    let (state, _) = table.play(&position, |_, _| None);
    let start = table.marking(&state, "me");
    let mut cast = false;
    let (after, _) = table.play(&position, |state, request| {
        if !cast {
            cast = true;
            return cast_of(state, request);
        }
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
        let idle = request.options.iter().position(pass).unwrap_or(0);
        (!mine || !state.stack.is_empty()).then_some(idle)
    });
    let expected = seen(&table.marking(&after, "me"));
    let net = table.net;
    let casts: Vec<_> = net
        .enabled_transitions(&start)
        .into_iter()
        .filter(|t| t.is("cast") && t.card == Some("Living Death".into()))
        .collect();
    assert!(!casts.is_empty(), "the net lets it be cast");
    let mut made = Marking::new();
    for t in casts {
        made = net.resolve_held(&net.fire(&start, &t));
        // the triggers, one after the other
        for step in 0.. {
            assert!(step < 100, "the triggers do not end");
            let waiting = net.enabled_transitions(&made);
            let Some(trigger) = waiting.iter().find(|t| t.is("trigger")) else {
                break;
            };
            made = net.resolve_held(&net.fire(&made, trigger));
        }
        assert_eq!(seen(&made), expected, "{}", t.id);
    }
    made
}

#[test]
fn graveyards_and_boards_are_exchanged() {
    let made = same(
        [&["Grizzly Bears", "Zulaport Cutthroat"], &["Grizzly Bears"]],
        [
            &["Soul Warden", "Lone Missionary", "Grizzly Bears", "Swamp"],
            &["Grizzly Bears", "Grizzly Bears"],
        ],
    );
    assert_eq!(made.of("creatures:me"), 3.0);
    assert_eq!(made.of("creatures:opponent"), 2.0);
}

#[test]
fn two_watchers_that_enter_together_see_each_other() {
    same(
        [&[], &["Zulaport Cutthroat", "Zulaport Cutthroat"]],
        [&["Soul Warden", "Soul Warden"], &["Soul Warden"]],
    );
}

#[test]
fn with_no_creature_anywhere_nothing_happens() {
    let made = same([&["Swamp"], &["Swamp"]], [&["Swamp"], &[]]);
    assert_eq!(made.of("creatures:me"), 0.0);
    assert_eq!(made.of("perms:me"), 1.0);
}
