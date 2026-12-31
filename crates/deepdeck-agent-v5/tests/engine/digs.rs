//! A swap that untaps its own source and draws two cards for one: played again until the card that wins has come, wherever it is
//! in the library, then the win. Without that card, no win is told.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};

const LENS: Printed = (
    "Sly Lens",
    "Artifact",
    "{1}",
    "",
    "When this artifact enters or leaves the battlefield, you may tap or untap target creature.",
);
const SCRAPS: Printed = (
    "Warm Scraps",
    "Artifact",
    "{1}",
    "",
    "When this artifact enters, you may discard a card. If you do, draw two cards.",
);
const PRESS: Printed = (
    "Spark Press",
    "Artifact",
    "{2}",
    "",
    "When this artifact enters, it deals 2 damage to any target.",
);
const SWAPPER: Printed = (
    "Scrap Swapper",
    "Creature — Goblin Artificer",
    "{R}",
    "1/1",
    "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
);
const WALL: Printed = ("Plain Wall", "Creature — Wall", "{2}", "0/7", "Defender");
const LANTERN: Printed = (
    "Old Lantern",
    "Artifact",
    "{1}",
    "",
    "Sacrifice this artifact: You gain 1 life.",
);
const ROD: Printed = (
    "Ember Rod",
    "Artifact",
    "{1}",
    "",
    "Sacrifice this artifact: It deals 1 damage to target creature.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// The turn played with this library, its top card first: who won it, what was played, and what the agent counted.
fn turn(library: &[&str], lands: usize) -> (Option<String>, Vec<String>, Vec<String>) {
    turn_against(library, lands, &["Plain Wall"])
}

/// The same against this board: what may be sacrificed there is, once a repetition of mine has begun and a move of it waits.
fn turn_against(
    library: &[&str],
    lands: usize,
    theirs: &[&str],
) -> (Option<String>, Vec<String>, Vec<String>) {
    let cards = Match::new(
        &[LENS, SCRAPS, PRESS, SWAPPER, MOUNTAIN],
        &[WALL, LANTERN, MOUNTAIN],
    );
    // (no land: the card found has to be given up, and swapped in)
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Warm Scraps", "Mountain"]), "landsPlayedThisTurn": 1,
         "battlefield": named(&["Scrap Swapper", "Sly Lens"]),
         "graveyard": named(&["Warm Scraps"]), "library": named(library)},
        {"playerId": "opponent", "life": 5, "battlefield": named(theirs), "library": named(&["Mountain"; 12])},
    ]});
    let mut there = there;
    let board = there["players"][0]["battlefield"].as_array_mut();
    board
        .expect("a board")
        .extend(named(&vec!["Mountain"; lands]));
    let mut mine = vec!["Warm Scraps", "Mountain", "Scrap Swapper", "Sly Lens"];
    mine.push("Warm Scraps");
    mine.extend(vec!["Mountain"; lands]);
    mine.extend(library);
    played(&cards, &there, &mine)
}

/// The turn played from this position, my deck being these cards.
fn played(
    cards: &Match,
    there: &Value,
    mine: &[&str],
) -> (Option<String>, Vec<String>, Vec<String>) {
    let agent = cards.agent_with_copies(&|name| mine.iter().filter(|card| **card == name).count());
    let mut done: Vec<String> = vec![];
    let won = cards.outcome(there, |state, request| {
        agent.remember_stack(&asked(state, request));
        if request.player_id != "me" {
            let mut options = request.options.iter();
            let used = options.position(|o| o.label.contains("Old Lantern"));
            let used = used.filter(|_| {
                let counters = agent.value_counters.borrow();
                let begun = counters
                    .iter()
                    .any(|(what, _)| what.as_str() == "script.begun");
                // (with my swapper tapped I have nothing to do but pass, and the Engine does not ask me)
                let ready = |card: &Value| {
                    card["definition"]["name"] == "Scrap Swapper"
                        && !card["tapped"].as_bool().unwrap_or(false)
                };
                let shown = serde_json::to_value(state).expect("plain data");
                let mine = shown["players"][0]["battlefield"].as_array();
                begun
                    && !state.stack.is_empty()
                    && request.kind == DecisionKind::Priority
                    && mine.is_some_and(|cards| cards.iter().any(ready))
            });
            return used.unwrap_or_else(|| nothing(request));
        }
        let taken = answer(&agent, state, request);
        if request.kind == DecisionKind::Priority || request.options.len() > 1 {
            let why = agent
                .explanation
                .borrow()
                .as_ref()
                .map(|told| told.get("reason").py_str());
            done.push(format!(
                "{}  [{}]",
                request.options[taken].label,
                why.unwrap_or_default()
            ));
        }
        taken
    });
    let counters = agent.value_counters.borrow();
    let counted = counters
        .iter()
        .map(|(what, n)| format!("{what} {n}"))
        .collect();
    (won, done, counted)
}

fn library(found_at: usize) -> Vec<&'static str> {
    let mut cards = vec!["Mountain"; 12];
    cards[found_at] = "Spark Press";
    cards
}

#[test]
fn the_card_that_wins_is_dug_for_from_the_top_of_the_library() {
    let (won, done, counted) = turn(&library(0), 0);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
}

/// With the mana to cast it, nothing more is drawn once it has come: the very last card of the library is reached.
#[test]
fn the_card_that_wins_is_the_last_of_the_library() {
    let (won, done, counted) = turn(&library(11), 2);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
}

/// Without that mana it has to be given up, which draws two more: it is found as deep as it can be used.
#[test]
fn the_card_that_wins_is_dug_for_as_deep_as_it_can_be_used() {
    let (won, done, counted) = turn(&library(9), 0);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
    let round = |k: &String| k.starts_with("script.played");
    assert!(counted.iter().any(round), "{counted:#?}");
}

/// What they do while a move of it waits is let resolve when all that is left of it is still there.
#[test]
fn an_answer_that_changes_nothing_does_not_end_it() {
    let (won, done, counted) = turn_against(&library(6), 2, &["Plain Wall", "Old Lantern"]);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
    let stands = |k: &String| k.starts_with("script.stands");
    assert!(counted.iter().any(stands), "{done:#?} {counted:#?}");
}

/// A permanent that is tapped as the round trip begins, and not any more when it is made again: it is the same round trip.
#[test]
fn a_round_trip_that_begins_with_a_tapped_permanent_is_made_again() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[WALL, MOUNTAIN]);
    let mut there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1,
         "battlefield": named(&["Scrap Swapper", "Spark Press"]),
         "graveyard": named(&["Sly Lens"]), "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 19, "battlefield": named(&["Plain Wall"]), "library": named(&["Mountain"; 12])},
    ]});
    there["players"][0]["battlefield"][1] = at("Spark Press", json!({"tapped": true}));
    let mut mine = vec!["Scrap Swapper", "Spark Press", "Sly Lens"];
    mine.extend(["Mountain"; 12]);
    let (won, done, counted) = played(&cards, &there, &mine);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
}

/// Seventeen life: the swap that brings the damage back sets off two triggers of mine at once, whose order I am asked.
#[test]
fn a_long_repetition_is_played_to_its_end_with_two_triggers_to_order() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[WALL, MOUNTAIN]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1,
         "battlefield": named(&["Scrap Swapper", "Sly Lens"]),
         "graveyard": named(&["Spark Press"]), "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 17, "battlefield": named(&["Plain Wall"]), "library": named(&["Mountain"; 12])},
    ]});
    let mut mine = vec!["Scrap Swapper", "Spark Press", "Sly Lens"];
    mine.extend(["Mountain"; 12]);
    let (won, done, counted) = played(&cards, &there, &mine);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
    let begun = |k: &String| k == "script.begun 1";
    assert!(counted.iter().any(begun), "{done:#?} {counted:#?}");
}

/// One lens swapped for the other untaps the swapper twice: it deals its damage over the second trigger, or never again.
#[test]
fn an_ability_is_activated_while_a_trigger_that_untaps_its_source_waits() {
    const THROWER: Printed = (
        "Scrap Thrower",
        "Creature — Goblin Artificer",
        "{R}",
        "1/1",
        "{T}: This creature deals 1 damage to any target.\n{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
    );
    let cards = Match::new(&[LENS, THROWER, MOUNTAIN], &[WALL, MOUNTAIN]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1,
         "battlefield": named(&["Scrap Thrower", "Sly Lens"]),
         "graveyard": named(&["Sly Lens"]), "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 4, "battlefield": named(&["Plain Wall"]), "library": named(&["Mountain"; 12])},
    ]});
    let mut mine = vec!["Scrap Thrower", "Sly Lens", "Sly Lens"];
    mine.extend(["Mountain"; 12]);
    let (won, done, counted) = played(&cards, &there, &mine);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
}

/// The mana is in the lands, as in a real game: the ability that untaps the swapper is paid from them, then the swaps are free.
#[test]
fn lands_are_tapped_for_the_first_move_of_a_repetition() {
    const FORGE: Printed = (
        "Scrap Forge",
        "Artifact",
        "{2}",
        "",
        "{2}, {T}, Sacrifice another artifact: You gain 1 life.",
    );
    let cards = Match::new(&[LENS, PRESS, FORGE, SWAPPER, MOUNTAIN], &[WALL, MOUNTAIN]);
    let mut there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1,
         "battlefield": named(&["Scrap Swapper", "Spark Press", "Sly Lens", "Scrap Forge", "Mountain", "Mountain"]),
         "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 9, "battlefield": named(&["Plain Wall"]), "library": named(&["Mountain"; 12])},
    ]});
    there["players"][0]["battlefield"][0] = at("Scrap Swapper", json!({"tapped": true}));
    let mut mine = vec!["Scrap Swapper", "Spark Press", "Sly Lens", "Scrap Forge"];
    mine.extend(["Mountain"; 14]);
    let (won, done, counted) = played(&cards, &there, &mine);
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
}

/// They kill the swapper that turns in the middle of the repetition: it is looked for again from there, with the other one.
#[test]
fn a_repetition_goes_on_after_they_remove_a_piece_of_it() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[WALL, ROD, MOUNTAIN]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1,
         "battlefield": named(&["Scrap Swapper", "Scrap Swapper", "Sly Lens"]),
         "graveyard": named(&["Spark Press"]), "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 17, "battlefield": named(&["Plain Wall", "Ember Rod"]), "library": named(&["Mountain"; 12])},
    ]});
    let mut mine = vec!["Scrap Swapper", "Scrap Swapper", "Spark Press", "Sly Lens"];
    mine.extend(["Mountain"; 12]);
    let agent = cards.agent_with_copies(&|name| mine.iter().filter(|card| **card == name).count());
    let (mut done, mut removed): (Vec<String>, bool) = (vec![], false);
    let won = cards.outcome(&there, |state, request| {
        agent.remember_stack(&asked(state, request));
        if request.player_id == "me" {
            let taken = answer(&agent, state, request);
            done.push(request.options[taken].label.clone());
            return taken;
        }
        let shown = serde_json::to_value(state).expect("plain data");
        let board = shown["players"][0]["battlefield"].as_array();
        let turned = board.into_iter().flatten().find(|card| {
            card["definition"]["name"] == "Scrap Swapper" && card["tapped"].as_bool() == Some(true)
        });
        let id = turned.and_then(|card| card["instanceId"].as_str());
        // (once its swap has resolved, over the triggers that follow)
        let waits = done.len() > 8
            && state.stack.iter().all(|item| {
                serde_json::to_value(item).expect("plain data")["abilityKind"] == "triggeredAbility"
            });
        let kills = id
            .filter(|_| waits && !state.stack.is_empty())
            .and_then(|id| {
                request.options.iter().position(|option| {
                    let option = serde_json::to_value(option).expect("plain data");
                    let label = option["label"].as_str().unwrap_or_default();
                    label.contains("Ember Rod") && option.to_string().contains(id)
                })
            });
        if kills.is_some() {
            removed = true;
            done.push("(they remove it)".to_owned());
        }
        kills.unwrap_or_else(|| nothing(request))
    });
    assert!(removed, "{done:#?}");
    let counted = agent.value_counters.borrow();
    assert_eq!(won.as_deref(), Some("me"), "{done:#?} {counted:#?}");
}

#[test]
fn nothing_is_dug_for_when_no_card_wins() {
    let (won, done, counted) = turn(&["Mountain"; 12], 0);
    assert_eq!(won, None, "{done:#?} {counted:#?}");
    let told = |k: &String| k.starts_with("dig.found") || k.starts_with("dig.wins");
    assert!(!counted.iter().any(told), "{done:#?} {counted:#?}");
}
