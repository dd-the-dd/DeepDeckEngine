//! Spells that can't be countered: Veil of Summer, a permanent that says it of others, a card that says it of itself. The
//! Engine plays, the net and the agent must see the same.

use crate::storm::MEMNITE;
use crate::{Match, Printed, answer, asked, at, nothing, read};
use deepdeck_engine_runtime::engine::{DecisionKind, GameState, LegalAction};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Live, Marking, ir};
use serde_json::{Value, json};

const VEIL: Printed = (
    "Veil of Summer",
    "Instant",
    "{G}",
    "",
    "Draw a card if an opponent has cast a blue or black spell this turn. Spells you control can't be countered this turn. You and permanents you control gain hexproof from blue and from black until end of turn.",
);
const SPIKE: Printed = (
    "Lava Spike",
    "Sorcery",
    "{R}",
    "",
    "Lava Spike deals 3 damage to target player or planeswalker.",
);
const BARGAIN: Printed = (
    "Poor Bargain",
    "Sorcery",
    "{R}",
    "",
    "You lose 3 life. Draw a card.",
);
const COUNTERSPELL: Printed = (
    "Counterspell",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell.",
);
const LEAK: Printed = (
    "Mana Leak",
    "Instant",
    "{1}{U}",
    "",
    "Counter target spell unless its controller pays {3}.",
);
const FORCE: Printed = (
    "Force of Will",
    "Instant",
    "{3}{U}{U}",
    "",
    "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
);
const FLUSTERSTORM: Printed = (
    "Flusterstorm",
    "Instant",
    "{U}",
    "",
    "Counter target instant or sorcery spell unless its controller pays {1}.\nStorm (When you cast this spell, copy it for each spell cast before it this turn. You may choose new targets for the copies.)",
);
const CATCHER: Printed = (
    "Cursecatcher",
    "Creature — Merfolk Wizard",
    "{U}",
    "1/1",
    "Sacrifice Cursecatcher: Counter target instant or sorcery spell unless its controller pays {1}.",
);
const SHEPHERD: Printed = (
    "Allosaurus Shepherd",
    "Creature — Elf Shaman",
    "{G}",
    "1/1",
    "This spell can't be countered.\nGreen spells you control can't be countered.",
);
const CHALICE: Printed = (
    "Chalice of the Void",
    "Artifact",
    "{X}{X}",
    "",
    "Chalice of the Void enters with X charge counters on it.\nWhenever a player casts a spell with mana value equal to the number of charge counters on Chalice of the Void, counter that spell.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// I cast `spell`, the opponent answers with `counter`, and v5 speaks: who has won by the end of the turn, and whether v5
/// cast the card it holds.
fn countered(
    spell: Printed,
    lives: (i64, i64),
    held: Printed,
    lands: &[&str],
    counter: Printed,
    held_back: usize,
) -> (Option<String>, bool) {
    let cards = Match::new(&[held, spell, FOREST, MOUNTAIN, ISLAND], &[counter, ISLAND]);
    let ability = counter.1.contains("Creature");
    let mut table = named(&["Island", "Island"]);
    table.extend(named(&vec![counter.0; usize::from(ability)]));
    // (Force of Will exiles another one)
    let hand = named(&vec![counter.0; if ability { 0 } else { held_back + 1 }]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": lives.0, "hand": named(&[held.0, spell.0]),
         "battlefield": named(lands), "library": named(&["Forest"; 12])},
        {"playerId": "opponent", "life": lives.1, "hand": hand,
         "battlefield": table, "library": named(&["Island"; 12])}
    ]});
    let agent = cards.agent();
    let (mut cast, mut stopped, mut used) = (false, false, false);
    let mut heard: Vec<String> = vec![];
    let winner = cards.outcome(&there, |state, request| {
        // (the options of a spell differ by their target, not by their label: none of mine is on me)
        let named = |what: &str| {
            let on_me = |o: &LegalAction| json!(o.targets).to_string().contains("\"me\"");
            let mut options = request.options.iter();
            options.position(|o| o.label.contains(what) && !on_me(o))
        };
        let priority = request.kind == DecisionKind::Priority;
        if request.player_id != "me" {
            if priority && !stopped && state.stack.len() == 1 {
                stopped = true;
                let on = read(&state.stack[0].targets).json(false);
                assert!(
                    !on.contains("\"me\""),
                    "{} is on the opponent: {on}",
                    spell.0
                );
                return named(counter.0).expect("it can counter");
            }
            return nothing(request);
        }
        if !cast && priority {
            cast = true;
            return named(spell.0).expect("the spell can be cast");
        }
        if !stopped {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        let label = &request.options[taken].label;
        used |= label.contains(&format!("Cast {}", held.0));
        heard.push(format!(
            "{label} | {}",
            agent.last_decision_explanation().json(false)
        ));
        taken
    });
    assert!(cast && stopped, "the two spells were cast");
    println!("{heard:#?}");
    let sure = heard.iter().any(|h| h.contains("the stack wins"));
    assert!(
        !sure || winner.as_deref() == Some("me"),
        "it was sure to win"
    );
    (winner, used)
}

#[test]
fn v5_saves_the_spell_that_wins() {
    // (alone in their hand, then with another card there that they have no mana for)
    for more in [0, 1] {
        let lands = ["Forest", "Mountain"];
        let (winner, veiled) = countered(SPIKE, (20, 3), VEIL, &lands, COUNTERSPELL, more);
        assert!(veiled, "Veil answers the counterspell, {more} more in hand");
        assert_eq!(winner.as_deref(), Some("me"));
    }
}

/// The spell would kill me: the counterspell is welcome.
#[test]
fn v5_keeps_veil_when_the_spell_is_better_countered() {
    let (winner, veiled) = countered(
        BARGAIN,
        (3, 20),
        VEIL,
        &["Forest", "Mountain"],
        COUNTERSPELL,
        0,
    );
    assert!(!veiled, "Veil is kept");
    assert_eq!(winner, None);
}

/// A counterspell cast without its mana is one all the same.
#[test]
fn v5_saves_the_spell_from_a_force_of_will() {
    let (winner, veiled) = countered(SPIKE, (20, 3), VEIL, &["Forest", "Mountain"], FORCE, 1);
    assert!(veiled, "Veil answers it");
    assert_eq!(winner.as_deref(), Some("me"));
}

/// The spell and its copy ask for {1} each, and one land is left: paying is not enough.
#[test]
fn v5_counts_the_copies_of_a_flusterstorm() {
    let (winner, veiled) = countered(
        SPIKE,
        (20, 3),
        VEIL,
        &["Forest", "Mountain"],
        FLUSTERSTORM,
        0,
    );
    assert!(veiled, "Veil answers them");
    assert_eq!(winner.as_deref(), Some("me"));
}

/// An ability that counters is not read: v5 does not call the game won (`countered` checks it).
#[test]
fn v5_is_not_sure_to_win_under_an_ability_that_counters() {
    countered(SPIKE, (20, 3), BARGAIN, &["Mountain"], CATCHER, 0);
}

/// Three objects on the stack: mine counters theirs, and the spell under both resolves.
#[test]
fn v5_counters_the_counterspell() {
    let lands = ["Mountain", "Island", "Island"];
    let (winner, used) = countered(SPIKE, (20, 3), COUNTERSPELL, &lands, COUNTERSPELL, 0);
    assert!(used, "it counters the counterspell");
    assert_eq!(winner.as_deref(), Some("me"));
}

/// The tax is paid, and the spell resolves: Veil has nothing to save.
#[test]
fn v5_pays_the_tax_of_a_counterspell() {
    let (winner, _) = countered(SPIKE, (20, 3), VEIL, &["Mountain"; 4], LEAK, 0);
    assert_eq!(winner.as_deref(), Some("me"));
}

fn seen(net: &Live, state: &GameState) -> Marking {
    let decision = ir!({"playerId": "me", "observation": read(state)});
    net.settle(&marking_from_decision(net.net(), &decision, None))
}

/// A Chalice without a counter counters Memnite, but not once Veil has resolved: in the net as in the Engine.
#[test]
fn veil_lifts_a_chalice() {
    let cards = Match::new(&[VEIL, MEMNITE, FOREST], &[CHALICE, ISLAND]);
    let net = cards.net();
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Veil of Summer", "Memnite", "Forest"]),
         "battlefield": named(&["Forest"]), "library": named(&["Forest"; 12])},
        {"playerId": "opponent", "life": 20, "battlefield": named(&["Chalice of the Void"]),
         "library": named(&["Island"; 12])}
    ]});
    let castable = |state: &GameState| {
        let m = seen(&net, state);
        let moves = net.transitions.all();
        moves
            .iter()
            .filter(|t| t.is("cast") && t.card == Some("Memnite".into()))
            .any(|t| net.try_fire(&m, t).is_some())
    };
    let mut before = None;
    let mut after = None;
    let mut arrived = false;
    // (the Forest in hand: I am asked again once Memnite has resolved)
    let mut heard: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        let table = read(&state.players[0].battlefield).json(false);
        arrived |= table.contains("Memnite");
        heard.push(format!(
            "{} {:?} {} stack {} yard {} {:?}",
            request.player_id,
            request.kind,
            request.id,
            read(&state.stack).json(false),
            read(&state.players[0].graveyard).items().len(),
            request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
        ));
        if request.player_id != "me"
            || request.kind != DecisionKind::Priority
            || !state.stack.is_empty()
        {
            return Some(nothing(request));
        }
        let offered = asked(state, request).actions();
        let cast = |name: &str| {
            offered
                .iter()
                .position(|a| a.label().as_str().contains(&format!("Cast {name}")))
        };
        if before.is_none() {
            before = Some(castable(state));
            return cast("Veil");
        }
        if after.is_none() {
            after = Some(castable(state));
            return cast("Memnite");
        }
        Some(nothing(request))
    });
    assert_eq!(before, Some(false), "the Chalice counters it");
    assert_eq!(after, Some(true), "nothing counters it after Veil");
    assert!(
        arrived,
        "the Engine puts Memnite onto the battlefield: {heard:#?}"
    );
}

/// What the net holds of each, and nothing for a deck without such a card.
#[test]
fn the_net_knows_what_cannot_be_countered() {
    let net = Match::new(&[SHEPHERD, VEIL, SPIKE, FOREST], &[COUNTERSPELL, ISLAND]).net();
    let own = net.uncounterable.iter().filter(|u| u.card.is_some());
    assert_eq!(own.count(), 1, "{:?}", net.uncounterable);
    let others = net.uncounterable.iter().filter(|u| u.place.is_some());
    assert_eq!(others.count(), 2, "{:?}", net.uncounterable);
    assert!(net.uncounterable.iter().all(|u| u.side == "me"));
    let lasting = net.uncounterable.iter().filter_map(|u| u.place);
    let filled = |place| {
        net.transitions.all().iter().any(|t| {
            t.is("cast")
                && t.card == Some("Veil of Summer".into())
                && t.outputs.iter().any(|(p, _)| *p == place)
        })
    };
    assert_eq!(lasting.filter(|p| filled(*p)).count(), 1, "Veil fills it");
    let unread: Vec<_> = net.unclassified.keys().collect();
    assert!(
        !unread.iter().any(|k| k.contains("cantBeCountered")),
        "{unread:?}"
    );
    let plain = Match::new(&[SPIKE, MOUNTAIN], &[COUNTERSPELL, ISLAND]).net();
    assert!(plain.uncounterable.is_empty());
}
