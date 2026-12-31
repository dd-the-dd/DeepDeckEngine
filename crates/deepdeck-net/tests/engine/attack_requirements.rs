//! "This creature attacks each combat if able" (CR 508.1d), always or under delirium: the net ends the declaration of
//! attackers exactly when the Engine does.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEARS: Printed = ("Plain Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const BRUTE: Printed = (
    "Restless Brute",
    "Creature — Ogre",
    "{2}{R}",
    "3/3",
    "This creature attacks each combat if able.",
);
const SCOUT: Printed = (
    "Fevered Scout",
    "Creature — Human Shaman",
    "{R}",
    "1/1",
    "Delirium — As long as there are four or more card types among cards in your graveyard, this creature gets +2/+2, has flying, and attacks each combat if able.",
);
const PEACE: Printed = (
    "Heavy Peace",
    "Enchantment",
    "{2}{W}",
    "",
    "Creatures can't attack you.",
);
const TRINKET: Printed = ("Dull Trinket", "Artifact", "{1}", "", "");
const SPARK: Printed = (
    "Small Spark",
    "Instant",
    "{R}",
    "",
    "Small Spark deals 1 damage to any target.",
);

/// Whether the attack may end with nobody declared, in the net and in the Engine; None where the Engine asks nothing.
fn may_stay(mine: &[(&str, Value)], buried: &[&str], theirs: &[&str]) -> Option<(bool, bool)> {
    let mut deck = vec![BEARS, BRUTE, SCOUT, PEACE, TRINKET, SPARK];
    deck.extend([SWAMP; 12]);
    let table = Table::new(&deck, &deck);
    let library = vec![json!({"definitionId": "Swamp"}); 6];
    let mine: Vec<Value> = mine.iter().map(|(c, how)| at(c, how.clone())).collect();
    let theirs: Vec<Value> = theirs.iter().map(|c| at(c, json!({}))).collect();
    let buried: Vec<Value> = buried.iter().map(|c| json!({"definitionId": c})).collect();
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": mine, "graveyard": buried, "library": library.clone()},
        {"playerId": "opponent", "life": 20, "battlefield": theirs, "library": library},
    ]});
    let mut found = None;
    let _ = table.try_turns(&position, 1, |state, request| {
        if request.kind != DecisionKind::Attackers {
            return request
                .options
                .iter()
                .position(|o| o.label.contains("Pass"));
        }
        let ends = |o: &LegalAction| o.kind == ActionKind::FinishAttackers;
        let marking = table.net.settle(&table.marking(state, "me"));
        let moves = table.net.enabled_transitions(&marking);
        found = Some((
            moves.iter().any(|t| t.is("pass")),
            request.options.iter().any(ends),
        ));
        None
    });
    found
}

const TYPES: [&str; 4] = ["Swamp", "Dull Trinket", "Small Spark", "Plain Bears"];

#[test]
fn a_creature_that_attacks_if_able_does_not_stay_home() {
    let ready = |card| (card, json!({}));
    assert_eq!(
        may_stay(&[ready("Restless Brute")], &[], &[]),
        Some((false, false))
    );
    assert_eq!(
        may_stay(&[ready("Plain Bears")], &[], &[]),
        Some((true, true))
    );
}

#[test]
fn delirium_asks_for_the_attack_only_while_it_holds() {
    let ready = |card| (card, json!({}));
    assert_eq!(
        may_stay(&[ready("Fevered Scout")], &TYPES, &[]),
        Some((false, false))
    );
    assert_eq!(
        may_stay(&[ready("Fevered Scout")], &TYPES[..3], &[]),
        Some((true, true))
    );
}

#[test]
fn one_that_cannot_attack_is_asked_nothing() {
    let bears = ("Plain Bears", json!({}));
    let tapped = ("Restless Brute", json!({"tapped": true}));
    assert_eq!(may_stay(&[tapped, bears], &[], &[]), Some((true, true)));
    let brute = ("Restless Brute", json!({}));
    // (nobody may attack: the Engine does not ask, or lets the declaration end)
    let held = may_stay(&[brute], &[], &["Heavy Peace"]);
    assert!(held.is_none_or(|(net, engine)| net && engine), "{held:?}");
}
