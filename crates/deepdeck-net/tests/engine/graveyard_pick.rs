//! A permanent whose own enter trigger picks a card in the graveyard is cast whatever is there: with nothing to pick, the
//! trigger does nothing (CR 603.3d), and "you may" takes none.

use super::*;
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};
use std::collections::BTreeSet;
use std::io::Write;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
/// It may take one; it must; it may, after it mills.
const WITNESS: Printed = (
    "Eternal Witness",
    "Creature — Human Shaman",
    "{1}{G}{G}",
    "2/1",
    "When this creature enters, you may return target card from your graveyard to your hand.",
);
const FINDBROKER: Printed = (
    "Golgari Findbroker",
    "Creature — Elf Shaman",
    "{B}{B}{G}{G}",
    "3/4",
    "When this creature enters, return target permanent card from your graveyard to your hand.",
);
const OVERLORD: Printed = (
    "Overlord of the Balemurk",
    "Enchantment Creature — Avatar Horror",
    "{3}{B}{B}",
    "5/5",
    "Impending 5—{1}{B} (If you cast this spell for its impending cost, it enters with five time counters and isn't a creature until the last is removed. At the beginning of your end step, remove a time counter from it.)\nWhenever this permanent enters or attacks, mill four cards, then you may return a non-Avatar creature card or a planeswalker card from your graveyard to your hand.",
);

fn position(name: &str, graveyard: &[&str]) -> Value {
    let named = |cards: &[&str]| -> Vec<Value> {
        cards.iter().map(|c| json!({"definitionId": c})).collect()
    };
    let library = vec![json!({"definitionId": "Swamp"}); 15];
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": ["B", "B", "B", "G", "G"], "hand": named(&[name]),
         "graveyard": named(graveyard), "library": library},
        {"playerId": "opponent", "life": 20, "library": library},
    ]})
}

/// The cast of this card for its mana cost.
fn cast_of(state: &GameState, request: &EngineDecisionRequest, name: &str) -> Option<usize> {
    request.options.iter().position(|o| {
        let own = o.card_instance_id.as_ref();
        o.kind == ActionKind::CastSpell
            && o.decisions.get("useImpending") != Some(&json!(true))
            && own.is_some_and(|id| name_of(state, id) == name)
    })
}

/// What I have once it is there.
fn held(marking: &Marking) -> Vec<String> {
    let places = [
        "hand:me",
        "hand:me:Grizzly Bears",
        "creatures:me",
        "perms:me",
    ];
    places
        .iter()
        .map(|p| format!("{p}={}", marking.of(p)))
        .collect()
}

fn asked(card: Printed, may: bool) {
    let name = card.0;
    let mut deck = vec![card; 4];
    deck.extend([BEARS; 4]);
    deck.extend([SWAMP; 32]);
    let table = Table::new(&deck, &[SWAMP; 24]);
    let empty: &[&str] = &[];
    for graveyard in [empty, &["Grizzly Bears"][..]] {
        let position = position(name, graveyard);
        let (state, request) = table.play(&position, |_, _| None);
        assert!(
            cast_of(&state, &request, name).is_some(),
            "{name}: the Engine lets it be cast, {graveyard:?} in the graveyard"
        );
        let marking = table.marking(&state, "me");
        let moves = table.net.enabled_transitions(&marking);
        let casts: Vec<_> = moves
            .iter()
            .filter(|t| t.is("cast") && t.card == Some(name.into()))
            .collect();
        // which cards it may take, "" for none
        let picks: BTreeSet<String> = casts
            .iter()
            .map(|t| t.told("picks").text().to_owned())
            .collect();
        let mut expected: BTreeSet<String> = graveyard.iter().map(|c| (*c).to_owned()).collect();
        if may || graveyard.is_empty() {
            expected.insert(String::new());
        }
        assert_eq!(picks, expected, "{name}, {graveyard:?} in the graveyard");
        if !graveyard.is_empty() {
            continue;
        }
        // with nothing to take: the permanent is there and my hand is empty, as in the Engine
        let mut cast = false;
        let (after, _) = table.play(&position, |state, request| {
            if !cast {
                cast = true;
                return cast_of(state, request, name);
            }
            let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
            let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
            let idle = request.options.iter().position(pass).unwrap_or(0);
            (!mine || !state.stack.is_empty()).then_some(idle)
        });
        let read = held(&table.marking(&after, "me"));
        for t in casts {
            let made = table.net.settle(&table.net.fire(&marking, t));
            assert_eq!(held(&made), read, "{}", t.id);
        }
    }
    // (read in the log of a test that passes too)
    let mut all = 0;
    let mut without = 0;
    for t in table.net.transitions.all() {
        if t.is("cast") && t.card.is_some_and(|c| c.starts_with(name)) {
            all += 1;
            without += usize::from(!t.told("picks").truthy());
        }
    }
    let total = table.net.transitions.len();
    let _ = writeln!(
        std::io::stderr(),
        "CAST WITHOUT A PICK: {name}: {without} of its {all} casts, of the net's {total} moves"
    );
}

#[test]
fn it_may_take_one() {
    asked(WITNESS, true);
}
#[test]
fn it_must_take_one_if_there_is_one() {
    asked(FINDBROKER, false);
}
#[test]
fn it_mills_first() {
    asked(OVERLORD, true);
}
