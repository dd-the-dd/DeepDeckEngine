//! "You may pay ...": to pay and not to are played out; what the net does not read is answered by a stated rule.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};

const MENTOR: Printed = (
    "Mentor of the Meek",
    "Creature — Human Soldier",
    "{2}{W}",
    "2/2",
    "Whenever another creature you control with power 2 or less enters, you may pay {1}. If you do, draw a card.",
);
const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const GUIDE: Printed = (
    "Guide of Souls",
    "Creature — Human Cleric",
    "{W}",
    "1/2",
    "Whenever another creature you control enters, you gain 1 life and get {E} (an energy counter).\nWhenever you attack, you may pay {E}{E}{E}. When you do, put two +1/+1 counters and a flying counter on target attacking creature. It becomes an Angel in addition to its other types.",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const WALL: Printed = ("Wall", "Creature — Wall", "{1}{G}", "0/9", "");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// What the agent answers when its ability asks for a payment, or for a target once it is paid; the script plays the rest:
/// the card called `play`, and an attack with every creature.
fn answers(cards: &Match, there: &Value, play: &str) -> (Vec<String>, TreeAgent) {
    let agent = cards.agent();
    let mut said = vec![];
    cards.play(there, |state, request| {
        agent.remember_stack(&asked(state, request));
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let labelled = |word: &str| request.options.iter().position(|o| o.label.contains(word));
        if request.kind == DecisionKind::ResolutionChoice {
            let taken = answer(&agent, state, request);
            let option = &request.options[taken];
            let mut aimed = String::new();
            for card in state.players.iter().flat_map(|seat| &seat.battlefield) {
                let targets = format!("{:?}", option.targets);
                if targets.contains(&format!("{:?}", card.instance_id)) {
                    aimed.push_str(&card.definition.name);
                }
            }
            said.push(format!("{} {aimed}", option.label));
            return Some(taken);
        }
        let more = match request.kind {
            DecisionKind::Priority if !play.is_empty() => labelled(play),
            DecisionKind::Attackers => request.options.iter().position(|o| o.attacker_id.is_some()),
            _ => None,
        };
        Some(more.unwrap_or_else(|| nothing(request)))
    });
    (said, agent)
}

fn counted(agent: &TreeAgent, key: &str) -> bool {
    agent.value_counters.borrow().keys().any(|k| *k == *key)
}

/// One land: it draws a card, or it casts the spell that wins.
#[test]
fn a_card_is_paid_for_unless_its_mana_wins() {
    let cards = Match::new(&[MENTOR, MEMNITE, BOLT, MOUNTAIN], &[WALL]);
    for (life, wins) in [(20, false), (3, true)] {
        let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 20, "hand": named(if wins { &["Memnite", "Lightning Bolt"] } else { &["Memnite"] }),
             "battlefield": named(&["Mentor of the Meek", "Mountain"]), "library": named(&["Lightning Bolt"; 12])},
            {"playerId": "opponent", "life": life, "battlefield": named(&["Wall", "Wall"]), "library": named(&["Wall"; 12])},
        ]});
        let (said, agent) = answers(&cards, &there, "Memnite");
        let first = said.first().expect("the payment is asked");
        assert_eq!(first.starts_with("Decline"), wins, "{said:?}");
        let counters = agent.value_counters.borrow().clone();
        assert!(
            counted(&agent, "optional.weighed"),
            "{said:?} {counters:?} {:?}",
            agent.explanation.borrow()
        );
    }
}

/// The net does not read a trigger that follows a payment ("when you do") yet: the energy is paid and the greater attacker
/// chosen by the stated rules, both counted as unread, and Playbook v2 is asked nothing.
#[test]
fn what_follows_a_payment_is_answered_by_the_stated_rules() {
    let cards = Match::new(&[GUIDE, BEAR, MEMNITE, MOUNTAIN], &[WALL]);
    let there = json!({
    "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "counters": {"energy": 3},
         "battlefield": named(&["Guide of Souls", "Bear", "Memnite", "Mountain"]), "library": named(&["Mountain"; 12])},
        {"playerId": "opponent", "life": 4, "battlefield": named(&["Wall", "Wall", "Wall"]), "library": named(&["Wall"; 12])},
    ]});
    let (said, agent) = answers(&cards, &there, "");
    let counters = agent.value_counters.borrow().clone();
    let why = format!("{said:?} {counters:?} {:?}", agent.explanation.borrow());
    assert!(said.iter().any(|s| s.starts_with("Pay")), "{why}");
    assert!(said.iter().any(|s| s.ends_with(" Bear")), "{why}");
    for unread in ["optional.unread", "reflexiveTargets.unread"] {
        assert!(
            counted(&agent, &format!("{unread}.Guide of Souls")),
            "{why}"
        );
    }
}
