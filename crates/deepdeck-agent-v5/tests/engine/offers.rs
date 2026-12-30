//! A card given to cast without paying is weighed, whichever of its casts the board leaves open.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};
use serde_json::json;

const OUTBURST: Printed = (
    "Violent Outburst",
    "Instant",
    "{1}{R}{G}",
    "",
    "Cascade (When you cast this spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom in a random order.)\nCreatures you control get +1/+0 until end of turn.",
);
const VISIONARY: Printed = (
    "Elvish Visionary",
    "Creature — Elf Shaman",
    "{1}{G}",
    "1/1",
    "When this creature enters, draw a card.",
);
const ORB: Printed = (
    "Torpor Orb",
    "Artifact",
    "{2}",
    "",
    "Creatures entering don't cause abilities to trigger.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// The other deck holds a Torpor Orb: the net has two casts of the Visionary, one with its trigger and one without. In play or
/// not, only one of them can be made.
#[test]
fn a_creature_given_is_weighed_with_its_trigger_stopped_or_not() {
    let cards = Match::new(&[OUTBURST, VISIONARY, MOUNTAIN, FOREST], &[ORB, MOUNTAIN]);
    let named = |names: &[&str]| -> Vec<_> { names.iter().map(|n| at(n, json!({}))).collect() };
    for stopped in [false, true] {
        let theirs: &[&str] = if stopped { &["Torpor Orb"] } else { &[] };
        let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Violent Outburst"]),
             "battlefield": named(&["Mountain", "Mountain", "Forest"]), "library": named(&["Elvish Visionary"; 12])},
            {"playerId": "opponent", "life": 20, "battlefield": named(theirs), "library": named(&["Mountain"; 12])}]});
        let agent = cards.agent();
        let (mut cast, mut offered) = (false, 0);
        cards.play(&there, |state, request| {
            let options = &request.options;
            let spell = options.iter().position(|o| o.kind == ActionKind::CastSpell);
            if request.player_id != "me" || spell.is_none() {
                return Some(nothing(request));
            }
            if request.kind == DecisionKind::Priority {
                let first = !std::mem::replace(&mut cast, true);
                return if first { spell } else { Some(nothing(request)) };
            }
            offered += 1;
            Some(answer(&agent, state, request))
        });
        assert_eq!(offered, 1);
        let errors = agent.value_errors.borrow();
        assert!(errors.is_empty(), "{errors:?}");
        let counters = agent.value_counters.borrow();
        assert!(
            counters.keys().any(|k| *k == *"offer.weighed"),
            "{stopped}: {counters:?}"
        );
    }
}
