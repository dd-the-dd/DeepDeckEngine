//! Tokens made for one combat: they are owed a sacrifice at the next end step (mobilize, CR 702.181a), as the Engine pays it.

use super::lasting::{deck, idle};
use super::*;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};

const VOICE: Printed = (
    "Voice of Victory",
    "Creature — Human Bard",
    "{1}{W}",
    "1/3",
    "Mobilize 2 (Whenever this creature attacks, create two tapped and attacking 1/1 red Warrior creature tokens. Sacrifice them at the beginning of the next end step.)\nYour opponents can't cast spells during your turn.",
);
const PACKBEASTS: Printed = (
    "Dalkovan Packbeasts",
    "Creature — Ox",
    "{2}{W}",
    "0/4",
    "Vigilance\nMobilize 3 (Whenever this creature attacks, create three tapped and attacking 1/1 red Warrior creature tokens. Sacrifice them at the beginning of the next end step.)",
);
const BRIGADE: Printed = (
    "Shock Brigade",
    "Creature — Goblin Soldier",
    "{1}{R}",
    "1/3",
    "Menace (This creature can't be blocked except by two or more creatures.)\nMobilize 1 (Whenever this creature attacks, create a tapped and attacking 1/1 red Warrior creature token. Sacrifice it at the beginning of the next end step.)",
);
const HEADLINER: Printed = (
    "Stadium Headliner",
    "Creature — Goblin Warrior",
    "{R}",
    "1/1",
    "Mobilize 1 (Whenever this creature attacks, create a tapped and attacking 1/1 red Warrior creature token. Sacrifice it at the beginning of the next end step.)\n{1}{R}, Sacrifice this creature: It deals damage equal to the number of creatures you control to target creature.",
);
const STORMSINGER: Printed = (
    "Venerated Stormsinger",
    "Creature — Orc Cleric",
    "{3}{B}",
    "3/3",
    "Mobilize 1 (Whenever this creature attacks, create a tapped and attacking 1/1 red Warrior creature token. Sacrifice it at the beginning of the next end step.)\nWhenever this creature or another creature you control dies, each opponent loses 1 life and you gain 1 life.",
);
const ZURGO: Printed = (
    "Zurgo Stormrender",
    "Legendary Creature — Orc Warrior",
    "{R}{W}{B}",
    "3/3",
    "Mobilize 1 (Whenever this creature attacks, create a tapped and attacking 1/1 red Warrior creature token. Sacrifice it at the beginning of the next end step.)\nWhenever a creature token you control leaves the battlefield, draw a card if it was attacking. Otherwise, each opponent loses 1 life.",
);

/// It attacks; my second main and my end step, as the Engine plays them and as the net does from the first. (With a land
/// beside it: the Engine gives no priority to a player who can do nothing.)
fn attacks(card: Printed, tokens: usize, places: &[&str]) {
    let name = card.0;
    let table = Table::new(
        &deck(&[card]),
        &[("Island", "Basic Land — Island", "", "", ""); 24],
    );
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "beginningOfCombat", "players": [
        {"playerId": "me", "life": 20, "battlefield": [at(name, json!({})), at("Swamp", json!({}))],
         "library": vec![json!({"definitionId": "Swamp"}); 15]},
        {"playerId": "opponent", "life": 20, "library": vec![json!({"definitionId": "Island"}); 15]},
    ]});
    let mut attacked = false;
    let (mut before, mut after) = (None, None);
    let _ = table.try_turns(&position, 1, |state, request| {
        if request.player_id != "me" {
            return Some(idle(request));
        }
        if request.kind == DecisionKind::Attackers && !attacked {
            attacked = true;
            return request.options.iter().position(|o| o.attacker_id.is_some());
        }
        if request.kind == DecisionKind::Priority && state.stack.is_empty() {
            let field = state.players[0].battlefield.iter();
            let creatures = field
                .filter(|c| c.definition.type_line.contains("Creature"))
                .count();
            match state.step {
                GameStep::PostcombatMain => {
                    assert_eq!(creatures, 1 + tokens, "{name}, after combat");
                    before = Some(table.marking(state, "me"));
                }
                GameStep::EndStep => {
                    assert_eq!(creatures, 1, "{name}, at the end step");
                    after = Some(table.marking(state, "me"));
                }
                _ => {}
            }
        }
        Some(idle(request))
    });
    let before = before.expect("my second main");
    let after = after.expect("my end step");
    assert_eq!(before.of("creatures:me"), 1.0 + tokens as f64, "{name}");
    let ends = outcomes(&table.net, &before, "phase:me:end", |marking| {
        held(&table.net.settle(marking), places)
    });
    assert_eq!(ends, BTreeSet::from([held(&after, places)]), "{name}");
}

const BOARD: [&str; 4] = ["creatures:me", "perms:me", "gy:me", "exile:me"];
const LIVES: [&str; 5] = [
    "creatures:me",
    "perms:me",
    "gy:me",
    "lifeLost:opponent",
    "lifeGained:me",
];

#[test]
fn two_tokens_of_voice_of_victory() {
    attacks(VOICE, 2, &BOARD);
}
#[test]
fn three_tokens_of_dalkovan_packbeasts() {
    attacks(PACKBEASTS, 3, &BOARD);
}
#[test]
fn the_token_of_shock_brigade() {
    attacks(BRIGADE, 1, &BOARD);
}
#[test]
fn the_token_of_stadium_headliner() {
    attacks(HEADLINER, 1, &BOARD);
}
#[test]
fn the_token_of_venerated_stormsinger_dies() {
    // (it is sacrificed: what watches a death sees it, CR 701.21a)
    attacks(STORMSINGER, 1, &LIVES);
}
#[test]
fn the_token_of_zurgo_stormrender() {
    // (its second ability is declared unread: the lives are not asked)
    attacks(ZURGO, 1, &BOARD);
}
