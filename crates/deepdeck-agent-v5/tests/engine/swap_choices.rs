//! What the pieces of a swap deck ask as they come and go: the creature untapped, the card given for two others, the card
//! looked for and put into the graveyard. Each answered by what follows it.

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
const SEEKER: Printed = (
    "Scrap Seeker",
    "Creature — Goblin Artificer",
    "{1}",
    "1/2",
    "When this creature enters, you may search your library for an artifact card, put it into your graveyard, then shuffle.",
);
const SWAPPER: Printed = (
    "Scrap Swapper",
    "Creature — Goblin Artificer",
    "{R}",
    "1/1",
    "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
);
const TRINKET: Printed = ("Dull Trinket", "Artifact", "{1}", "", "");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const TITAN: Printed = ("Far Titan", "Creature — Giant", "{9}{R}{R}", "9/9", "");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// The turn from this position: the script plays the first option with this word, then nothing; the agent answers the rest.
/// What it said, in its order, and its reasons.
fn said(cards: &Match, there: &Value, play: &str) -> (Vec<String>, Vec<String>) {
    let agent = cards.agent();
    let (mut played, mut said, mut why) = (false, vec![], vec![]);
    cards.outcome(there, |state, request| {
        agent.remember_stack(&asked(state, request));
        if request.player_id != "me" {
            return nothing(request);
        }
        if request.kind == DecisionKind::Priority {
            let found = request.options.iter().position(|o| o.label.contains(play));
            let found = found.filter(|_| !played);
            played |= found.is_some();
            return found.unwrap_or_else(|| nothing(request));
        }
        if !played || request.options.len() < 2 {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        said.push(request.options[taken].label.clone());
        why.push(format!("{:?}", agent.explanation.borrow()));
        taken
    });
    assert!(played, "{play} could not be played");
    (said, why)
}

fn has(said: &[String], word: &str) -> bool {
    said.iter().any(|s| s.contains(word))
}

/// The lens comes in: my tapped creature is untapped, for its swap to be made again.
#[test]
fn my_tapped_creature_is_untapped() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[MOUNTAIN]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Sly Lens"]),
         "battlefield": [at("Scrap Swapper", json!({"tapped": true})), at("Mountain", json!({}))],
         "graveyard": named(&["Spark Press"]), "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 4, "library": named(&["Mountain"; 12])},
    ]});
    let (said, why) = said(&cards, &there, "Sly Lens");
    assert!(has(&said, "Perform"), "{said:?} {why:#?}");
    assert!(
        said.iter().any(|s| s.to_lowercase().contains("untap")),
        "{said:?} {why:#?}"
    );
}

/// The only creature there is mine, and it is ready: tapping it would only cost me its swap.
#[test]
fn my_ready_creature_is_not_tapped() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[MOUNTAIN]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Sly Lens"]),
         "battlefield": named(&["Scrap Swapper", "Mountain"]),
         "graveyard": named(&["Spark Press"]), "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 4, "library": named(&["Mountain"; 12])},
    ]});
    let (said, why) = said(&cards, &there, "Sly Lens");
    assert!(has(&said, "Decline"), "{said:?} {why:#?}");
}

/// One card for two: the card that will never be cast pays for them, not the one that is about to be.
#[test]
fn the_card_that_is_not_needed_pays_for_two() {
    let cards = Match::new(&[SCRAPS, GIANT, TITAN, MOUNTAIN], &[MOUNTAIN]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Warm Scraps", "Hill Giant", "Far Titan"]),
         "battlefield": named(&["Mountain"; 5]), "library": named(&["Hill Giant"; 12])},
        {"playerId": "opponent", "life": 20, "library": named(&["Mountain"; 12])},
    ]});
    let (said, why) = said(&cards, &there, "Warm Scraps");
    assert!(has(&said, "Discard Far Titan"), "{said:?} {why:#?}");
}

/// "Search your library for an artifact card, put it into your graveyard": the one the swap brings back to win.
#[test]
fn the_card_looked_for_goes_to_the_graveyard() {
    let cards = Match::new(&[SEEKER, PRESS, TRINKET, SWAPPER, MOUNTAIN], &[MOUNTAIN]);
    let mut library = named(&["Mountain"; 10]);
    library.extend(named(&["Dull Trinket", "Spark Press"]));
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Scrap Seeker"]),
         "battlefield": named(&["Scrap Swapper", "Dull Trinket", "Mountain", "Mountain"]), "library": library},
        {"playerId": "opponent", "life": 2, "library": named(&["Mountain"; 12])},
    ]});
    let (said, why) = said(&cards, &there, "Scrap Seeker");
    assert!(has(&said, "Perform"), "{said:?} {why:#?}");
    assert!(has(&said, "Spark Press"), "{said:?} {why:#?}");
}
